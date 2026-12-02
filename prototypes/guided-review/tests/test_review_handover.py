import copy
import json
from pathlib import Path
from http.server import ThreadingHTTPServer,SimpleHTTPRequestHandler
import threading
import queue
import subprocess
import sys
import functools
import pytest
import review_handover as r

EXAMPLE=Path(__file__).resolve().parents[1]/'examples/guided-demo'
def h():return r.read(EXAMPLE/'handover.json')
def action(kind='goto',url='',role='',name='',value=''):return dict(kind=kind,url=url,role=role,name=name,value=value)
@pytest.fixture
def preview():
    class Quiet(SimpleHTTPRequestHandler):
        def log_message(self,*_):pass
    server=ThreadingHTTPServer(('127.0.0.1',0),functools.partial(Quiet,directory=str(EXAMPLE)))
    thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start()
    value=h();value['review_url']=f'http://127.0.0.1:{server.server_port}/'
    yield value
    server.shutdown();server.server_close();thread.join()

def test_browser_origin_and_build_boundaries(preview):
    with r.Preview(preview)as browser:
        assert 'Invite a teammate'in browser.action(action(url=preview['review_url']))['dom']
        with pytest.raises(ValueError,match='origins'):browser.action(action(url='https://example.org/'))
        browser.h=dict(preview,build_id='a-different-build')
        with pytest.raises(ValueError,match='build changed'):browser.observe()

def test_preparation_explores_then_replays_scenarios_in_independent_contexts(preview,tmp_path):
    source=tmp_path/'handover.json';r.write(source,preview)
    calls=[]
    def model(wire,images,instructions,schema,cfg):
        calls.append(wire)
        if len(calls)==1:
            assert 'Invite a teammate'in wire['current']['dom']
            return dict(action=action(url='?view=pricing'),scripts=[],notes='')
        assert 'Choose the plan'in wire['current']['dom']
        scripts=[dict(id='team',title='Invite',purpose='Review invitation tone',change_ids=['invite-flow'],steps=[action(url='?view=team')],review_prompt='Does this explanation work?'),
                 dict(id='annual',title='Annual price',purpose='Review billing clarity',change_ids=['annual-pricing'],steps=[action(url='?view=pricing'),action('click',role='button',name='Annual')],review_prompt='Is the annual total clear?')]
        return dict(action=None,scripts=scripts,notes='Explored both views')
    plan=r.prepare(source,tmp_path/'prepared',model=model)
    assert len(calls)==2 and len(plan['scripts'])==2
    assert all(s['verified']for s in plan['scripts'])
    assert plan['scripts'][1]['observed']['build_id']==preview['build_id']
    assert (tmp_path/'prepared'/plan['scripts'][1]['evidence_image']).exists()
    assert 'exploration'not in plan and 'dom'not in plan['scripts'][0]['observed']

def test_inbox_combines_same_build_but_never_mixes_versions(tmp_path):
    a=h();a['changes']=a['changes'][:1];b=h();b['id']='another-agent';b['changes']=b['changes'][1:]
    r.write(tmp_path/'a.json',a);r.write(tmp_path/'b.json',b)
    assert len(r.load_handover(tmp_path)['changes'])==2
    b['build_id']='v2';r.write(tmp_path/'b.json',b)
    with pytest.raises(ValueError,match='one preview build'):r.load_handover(tmp_path)

def test_context_is_temporal_and_never_borrows_future_or_gap():
    s=dict(review_context_events=[dict(at_ms=1000,observed_until_ms=2000,script_id='a'),dict(at_ms=4000,observed_until_ms=6000,script_id='b')])
    assert r.source_context(s,2500,3000)==[]
    assert [x['script_id']for x in r.source_context(s,1500,4500)]==['a','b']
    assert r.source_context(s,500,900)==[]

def session():
    return dict(ended_at_ms=5000,notes=[dict(id='source1',author='You',at_ms=1500,text='Make the invitation confirmation clearer.',frame_id=None),
        dict(id='source2',author='You',at_ms=2500,text='There is also something odd elsewhere.',frame_id=None)],
        transcript=[],captures=[],final_report={},review_context_events=[],
        review_plan=dict(handover=h(),scripts=[],selected_change_ids=['invite-flow'],model_backend='codex'))
def result():
    return dict(summary='Invitation feedback and an unassigned concern.',items=[
        dict(title='Invitation confirmation',detail='Clarify the invitation confirmation.',kind='change',scope='changes',change_ids=['invite-flow'],source_ids=['source1'],evidence=[dict(source_id='source1',quote='Make the invitation confirmation clearer.')],frame_ids=[]),
        dict(title='Unclear other concern',detail='The target was not specified.',kind='question',scope='uncertain',change_ids=[],source_ids=['source2'],evidence=[dict(source_id='source2',quote='There is also something odd elsewhere.')],frame_ids=[])])
def test_export_keeps_unassigned_feedback_and_routes_only_matching_changes(tmp_path):
    r.write(tmp_path/'session.json',session())
    doc=r.export(tmp_path,model=lambda *a:result())
    assert len(doc['items'])==2 and doc['items'][1]['change_ids']==[]
    packet=r.read(next((tmp_path/'implementation-handoff').glob('agent-*.json')))
    assert len(packet['items'])==1 and len(packet['original_sources'])==1
    assert packet['unassigned_feedback_ids']==['feedback-002']
    assert 'accepted'not in doc and doc['not_shown_change_ids']==['invite-flow']
    returned=r.wait_feedback(tmp_path,agent='builder-invitations',timeout=1)
    assert returned['agent_id']=='builder-invitations'and len(returned['items'])==1

@pytest.mark.parametrize('defect',['scope','quote','source','frame'])
def test_invalid_attribution_cannot_be_exported(tmp_path,defect):
    r.write(tmp_path/'session.json',session());v=result()
    if defect=='scope':v['items'][0]['change_ids']=['annual-pricing']
    if defect=='quote':v['items'][0]['evidence'][0]['quote']='Invented words'
    if defect=='source':v['items'][0]['source_ids']=['missing']
    if defect=='frame':v['items'][0]['frame_ids']=['missing']
    with pytest.raises(ValueError):r.export(tmp_path,model=lambda *a:v)
    assert not(tmp_path/'implementation-handoff/feedback.json').exists()

def test_final_export_rejects_build_drift(tmp_path):
    s=session();s['review_context_events']=[dict(at_ms=1000,observed_until_ms=2000,build_id='changed')]
    r.write(tmp_path/'session.json',s)
    with pytest.raises(ValueError,match='changed build'):r.export(tmp_path,model=lambda *a:pytest.fail('No model call needed'))

def test_builder_plan_cannot_override_reviewer_connection(tmp_path,monkeypatch):
    s=session();s['review_plan']['model_backend']='builder-supplied-provider';r.write(tmp_path/'session.json',s)
    monkeypatch.setattr(r,'options',lambda:dict(backend='openrouter',model='fast',providers=[],organizer_model='reviewer-choice',organizer_providers=[]))
    observed=[]
    def model(*args):observed.append(args[-1]);return result()
    r.export(tmp_path,model=model)
    assert observed[0]['backend']=='openrouter'and observed[0]['model']=='reviewer-choice'

def test_verified_scenario_metadata_is_not_a_playback_schema_error():
    script=dict(id='x',title='X',purpose='Check',review_prompt='What do you think?',change_ids=['a'],steps=[action(url='/')],verified=True,observed={},evidence_image='x.png')
    r.validate_script(script,{'a'})

def test_persistent_browser_protocol_responds_without_closing_stdin(preview,tmp_path):
    script=dict(id='team',title='Team',purpose='Check',review_prompt='How does this feel?',change_ids=['invite-flow'],steps=[action(url=preview['review_url'])],verified=True,observed={},evidence_image='x.png')
    r.write(tmp_path/'session.json',dict(review_plan=dict(handover=preview,scripts=[script])))
    child=subprocess.Popen([sys.executable,'-u','-c','import sys,review_handover as r;r.serve(sys.argv[1],headed=False)',str(tmp_path)],
        cwd=Path(r.__file__).parent,stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True,encoding='utf-8')
    messages=queue.Queue()
    def reader():
        for line in child.stdout:messages.put(json.loads(line))
    threading.Thread(target=reader,daemon=True).start()
    try:
        child.stdin.write(json.dumps(dict(type='show',script_id='team',selected_change_ids=['invite-flow']))+'\n');child.stdin.flush()
        response=messages.get(timeout=10)
        while response['type']=='progress':response=messages.get(timeout=10)
        assert response['type']=='context',response
        assert response['context']['build_id']==preview['build_id']
        assert 'Invite a teammate'in response['context']['dom']
        # A failed show clears current. The subsequent poll used to receive no
        # response at all, leaving the native component permanently busy.
        for request,expected in [
            (dict(type='show',script_id='team',selected_change_ids=[],request_id=2),'error'),
            (dict(type='observe',request_id=3),'idle'),
            (dict(type='show',script_id='team',selected_change_ids=['invite-flow'],request_id=4),'context'),
        ]:
            child.stdin.write(json.dumps(request)+'\n');child.stdin.flush()
            response=messages.get(timeout=10)
            assert response['type']==expected,response
            assert response['request_id']==request['request_id']
    finally:
        child.stdin.write('{"type":"stop"}\n');child.stdin.flush();child.stdin.close()
        try:child.wait(timeout=5)
        except subprocess.TimeoutExpired:child.kill();child.wait()

def test_included_demo_server_lives_with_browser_worker(tmp_path,monkeypatch):
    import socket
    import httpx
    # Use a private ephemeral port, never an unrelated local development server.
    with socket.socket()as port:
        port.bind(('127.0.0.1',0));number=port.getsockname()[1]
    demo=h();demo['review_url']=f'http://127.0.0.1:{number}/'
    r.write(tmp_path/'handover.json',demo)
    (tmp_path/'index.html').write_text('owned demo preview',encoding='utf-8')
    monkeypatch.setattr(r,'DEMO_DIRECTORY',tmp_path)
    with r.demo_preview_server(demo):
        assert httpx.get(demo['review_url'],trust_env=False).text=='owned demo preview'
    with pytest.raises((httpx.ConnectError,httpx.ConnectTimeout)):httpx.get(demo['review_url'],timeout=1,trust_env=False)
    # A different builder handover must not start a server at that address.
    other=dict(demo,build_id='some-other-build')
    with r.demo_preview_server(other):
        with pytest.raises((httpx.ConnectError,httpx.ConnectTimeout)):httpx.get(demo['review_url'],timeout=1,trust_env=False)
