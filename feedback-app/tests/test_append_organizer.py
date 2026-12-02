"""Cache-prefix, accepted-state and restart invariants. No API calls."""
import copy
import json

import pytest
import agent
import append_organizer as append
import openrouter_partner as partner


def request(mode='reply', items=(), notes=()):
    return dict(mode=mode, current_turn_note_ids=[n['id'] for n in notes],
                session=dict(notes=list(notes), captures=[], transcript=[]),
                organizer_context=dict(items=list(items)), allow_visual_requests=True)


def test_accepts_only_native_delta_and_preserves_exact_prefix_across_restart(tmp_path):
    cfg=dict(model='anthropic/fixture', providers=['fixture'], zdr=True)
    sent=[]
    def remote(req,images,instructions,schema,**kw):
        sent.append(partner.body(req,images,instructions,schema,kw['config']))
        return {'operations':[{'text':'THIS RAW PROPOSAL WAS NEVER ACCEPTED'}]}
    a=request(notes=[dict(id='s1',author='You',text='Rename the CTA')])
    append.call(a,[],agent.ORGANIZER_SCHEMA,cfg,tmp_path,remote,lambda _:None)
    saved=json.loads((tmp_path/'.organizer-conversation.json').read_text())
    assert 'THIS RAW PROPOSAL' not in json.dumps(saved)
    c1=dict(id='C1',kind='Change',text='Rename CTA',source_note_ids=['s1'])
    b=request(items=[c1],notes=a['session']['notes']+[dict(id='s2',author='You',text='Use Start')])
    append.call(b,[],agent.ORGANIZER_SCHEMA,cfg,tmp_path,remote,lambda _:None)
    first=copy.deepcopy(sent[0]['messages']);first[-1]['content'][-1].pop('cache_control')
    assert sent[1]['messages'][:len(first)] == first
    delta=json.loads(sent[1]['messages'][-2]['content'][0]['text'])['accepted_delta']
    assert delta == dict(upsert=[c1],removed=[])
    event=json.loads(sent[1]['messages'][-1]['content'][0]['text'].split('\n',1)[1])
    assert [n['id'] for n in event['new_sources']] == ['s2']
    assert sent[0]['session_id'] == sent[1]['session_id']
    assert sent[1]['messages'][-1]['content'][-1]['cache_control']=={'type':'ephemeral'}


def test_report_reuses_prefix_schema_and_appends_only_cleanup_delta(tmp_path):
    cfg=dict(model='anthropic/fixture',providers=['fixture'],zdr=True)
    sent=[]
    def remote(req,images,instructions,schema,**kw):
        sent.append(partner.body(req,images,instructions,schema,kw['config']))
        return {}
    a=request(items=[dict(id='C1',text='Old',kind='Change')],notes=[dict(id='s1',author='You',text='Feedback')])
    append.call(a,[],agent.ORGANIZER_SCHEMA,cfg,tmp_path,remote,lambda _:None)
    b=copy.deepcopy(a);b.update(mode='summary',current_turn_note_ids=[],visual_timeline=[{'large':'unused'}])
    b['organizer_context']['items'][0]['text']='Cleaned'
    append.call(b,[],agent.ORGANIZER_SCHEMA,cfg,tmp_path,remote,lambda _:None)
    assert sent[0]['messages'][0] == sent[1]['messages'][0]
    assert sent[0]['response_format'] == sent[1]['response_format']
    assert len(sent[1]['messages']) == len(sent[0]['messages'])+2
    wire=json.loads(sent[1]['messages'][-1]['content'][0]['text'].split('\n',1)[1])
    assert wire['mode']=='summary' and wire['new_sources']==[]
    assert 'visual_timeline' not in wire and 'organizer_context' not in wire
    assert json.loads(sent[1]['messages'][-2]['content'][0]['text'])['accepted_delta']['upsert'][0]['text']=='Cleaned'


def test_failed_response_does_not_commit_proposal_and_retry_keeps_source_once(tmp_path):
    cfg=dict(model='anthropic/fixture',providers=['fixture'],zdr=True)
    a=request(notes=[dict(id='s1',author='You',text='Feedback')])
    def fail(req,images,instructions,schema,**kw):
        partner.body(req,images,instructions,schema,kw['config'])
        raise ValueError('Timeout')
    with pytest.raises(ValueError): append.call(a,[],agent.ORGANIZER_SCHEMA,cfg,tmp_path,fail,lambda _:None)
    seen=[]
    def remote(req,images,instructions,schema,**kw):
        seen.append(partner.body(req,images,instructions,schema,kw['config']))
        return {}
    append.call(a,[],agent.ORGANIZER_SCHEMA,cfg,tmp_path,remote,lambda _:None)
    assert json.loads(seen[0]['messages'][-2]['content'][0]['text'])['accepted_delta']=={'upsert':[],'removed':[]}
    wire=json.loads(seen[0]['messages'][-1]['content'][0]['text'].split('\n',1)[1])
    assert not wire['new_sources'] and wire['current_turn_note_ids']==['s1']


def test_source_changes_fail_closed_and_removals_are_explicit():
    state=append.initial('test')
    a=request(items=[dict(id='C1',text='old',kind='Change')],notes=[dict(id='s1',author='You',text='Original')])
    state,_=append.prepare(a,state);state['pending']=True
    b=copy.deepcopy(a);b['organizer_context']['items']=[]
    state,_=append.prepare(b,state)
    assert json.loads(state['messages'][-1]['content'][0]['text'])['accepted_delta']['removed']==['C1']
    b['session']['notes'][0]['text']='Edited'
    with pytest.raises(ValueError):append.prepare(b,state)
