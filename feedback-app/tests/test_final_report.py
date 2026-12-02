import copy
import json
from pathlib import Path

import pytest
from PIL import Image
import agent
import append_organizer as append
import final_report
import openrouter_partner as partner

CFG = dict(model='anthropic/fixture', providers=['fixture'], zdr=True, reasoning={'effort':'low'})


def request():
    return dict(mode='summary', session=dict(notes=[
        dict(id='u', author='You', text='This is an existing rotating shape, not a replacement idea.'),
        dict(id='q', author='Agent', kind='Question', text='Which view?', answer='The existing one.', resolved=True),
        dict(id='old', author='Agent', kind='Theme', text='Replace the shape.')],
        transcript=[dict(note_id='u', text='This is an existing rotating shape, not a replacement idea.', started_at_ms=10, ended_at_ms=20)],
        captures=[dict(id='f', image='f.png', at_ms=10, window='Fixture')], strokes=[]),
        organizer_context=dict(items=[dict(id='old', kind='Theme', text='Replace the shape.')]))


def response(report=None, frames=()):
    return dict(visual_requests=list(frames), final_report=report, metrics=dict(total_ms=10, usage=dict(cost=.001)))


def report(frames=()):
    return dict(summary='Review of the current interface.', items=[dict(title='Hero', kind='Feedback',
        detail='The reviewer described the existing rotating shape; no replacement was requested.', frame_ids=list(frames))])


def test_report_retrieves_requested_saved_pixels_and_keeps_ledger_unchanged(tmp_path):
    req=request(); before=copy.deepcopy(req)
    Image.new('RGB',(40,20),'black').save(tmp_path/'f.png')
    Image.new('RGB',(40,20),'red').save(tmp_path/'annotated-f.png')
    sent=[]
    def remote(r,images,instructions,schema,**kw):
        sent.append((partner.body(r,images,instructions,schema,kw['config']), images))
        return response(frames=['f']) if len(sent)==1 else response(report(['f']))
    value=final_report.run(req,tmp_path,agent.ORGANIZER_SCHEMA,CFG,remote)
    assert len(sent)==2 and not sent[0][1]
    assert sent[1][1]==[tmp_path/'annotated-f.png']
    assert sent[0][0]['messages'][0]==sent[1][0]['messages'][0]
    assert sent[0][0]['response_format']==sent[1][0]['response_format']
    assert value['report_retrieval']['frame_ids']==['f']
    assert value['metrics']['usage']['cost']==.002
    assert value['final_report']['questions_and_answers'][0]['answer']=='The existing one.'
    assert value['observations']==[] and value['question_answers']==[]
    assert req==before  # Preliminary mistaken item and actual Q&A are never rewritten.
    assert (tmp_path/'final-report.md').is_file()


def test_final_report_uses_compact_handover_without_repeated_draft_history(tmp_path):
    req=request(); captured=[]
    state=append.initial('test')
    state['messages']=[dict(role='assistant',content='UNTRUSTWORTHY REPEATED DRAFT HISTORY')]*10
    (tmp_path/'.organizer-conversation.json').write_text(json.dumps(state))
    def final(r,images,instructions,schema,**kw):
        captured.append(partner.body(r,images,instructions,schema,kw['config']))
        return dict(final_report=report(),visual_requests=[],metrics={})
    value=final_report.run(req,tmp_path,agent.ORGANIZER_SCHEMA,CFG,final)
    assert len(captured[0]['messages'])==2
    assert 'UNTRUSTWORTHY' not in json.dumps(captured)
    wire=json.loads(captured[0]['messages'][-1]['content'][0]['text'].split('\n',1)[1])
    assert wire['original_narration'][0]['text']==req['session']['notes'][0]['text']
    assert wire['actual_questions_and_answers'][0]['id']=='q'
    assert 'Replace the shape.' not in json.dumps(wire)
    assert 'text' not in wire['preliminary_topic_outline'][0]
    assert value['summary'].startswith('# Review report')


def test_unknown_image_cannot_be_requested_or_attached(tmp_path):
    for answer in (response(frames=['unknown']), response(report(['unknown']))):
        with pytest.raises(ValueError,match='screenshot'):
            final_report.run(request(),tmp_path,agent.ORGANIZER_SCHEMA,CFG,lambda *a,**k:answer)


def test_summary_entry_bypasses_observers_matching_and_cleanup(tmp_path,monkeypatch):
    req=request(); source=tmp_path/'request.json';source.write_text(json.dumps(req))
    monkeypatch.setattr(final_report,'run',lambda r,*a,**k: {'final_report':report(), 'summary':'Done'})
    monkeypatch.setattr(agent,'run_remote',lambda *a,**k:pytest.fail('Legacy pipeline invoked'))
    assert agent.run(source,config=dict(CFG,semantic_pipeline=True))['summary']=='Done'


def test_uninspected_attachment_is_reviewed_instead_of_silently_removed(tmp_path):
    Image.new('RGB',(40,20),'red').save(tmp_path/'f.png')
    images_seen=[]
    def remote(r,images,*a,**k):
        images_seen.append(images)
        return response(report(['f']))
    value=final_report.run(request(),tmp_path,agent.ORGANIZER_SCHEMA,CFG,remote)
    assert value['final_report']['items'][0]['detail']==report()['items'][0]['detail']
    assert value['final_report']['items'][0]['frame_ids']==['f']
    assert images_seen==[[],[tmp_path/'f.png']]
    assert value['report_retrieval']['uninspected_references_omitted']==[]
    assert value['report_retrieval']['attachment_review_requests']==[['f']]


def test_live_selected_evidence_is_inspected_on_first_report_turn(tmp_path):
    req=request();req['session']['live_topics']=[dict(title='Hero',summary='Current shape',frame_ids=['f'])]
    Image.new('RGB',(40,20),'red').save(tmp_path/'f.png')
    def remote(r,images,*a,**k):
        assert images==[tmp_path/'f.png']
        assert r['_wire_context']['screenshot_results']==[dict(id='f',image_index=0)]
        assert r['_wire_context']['preliminary_topic_outline'][0]['summary']=='Current shape'
        return response(report(['f']))
    value=final_report.run(req,tmp_path,agent.ORGANIZER_SCHEMA,CFG,remote)
    assert value['report_retrieval']['calls']==1
    assert value['final_report']['items'][0]['frame_ids']==['f']


def test_attachment_budget_failure_never_publishes_an_incomplete_report(tmp_path):
    req=request();req['session']['captures']=[]
    for i in range(final_report.MAX_CALLS):
        req['session']['captures'].append(dict(id=f'f{i}',image=f'f{i}.png'))
        Image.new('RGB',(40,20),'red').save(tmp_path/f'f{i}.png')
    count=0
    def remote(*a,**k):
        nonlocal count
        value=response(report([f'f{count}']));count+=1
        return value
    with pytest.raises(ValueError,match='attachment review'):
        final_report.run(req,tmp_path,agent.ORGANIZER_SCHEMA,CFG,remote)
    assert not (tmp_path/'final-report.json').exists()


def test_seed_breadth_keeps_one_view_per_topic_before_comparisons():
    outline=[dict(frame_ids=[f'a{i}',f'b{i}'])for i in range(18)]
    known={fid:{}for topic in outline for fid in topic['frame_ids']}
    assert final_report.seed_frames(outline,known)==[f'a{i}'for i in range(final_report.INITIAL_IMAGES)]


def test_earlier_topic_view_survives_a_later_updated_selection():
    req=request();req['session']['live_topics']=[dict(id='old',title='Topic',summary='Problem then success',frame_ids=['after'])]
    req['session']['notes'][-1]['history']=[dict(before=dict(frame_id='before',frame_ids=[]))]
    outline=final_report.topic_outline(req)
    assert outline[0]['earlier_frame_ids']==['before']
    assert final_report.seed_frames(outline,dict(before={},after={}))==['before','after']


def test_image_id_label_stays_next_to_the_actual_image(tmp_path):
    Image.new('RGB',(40,20),'red').save(tmp_path/'f.png')
    body=partner.body(dict(request(),_image_labels=['f']),[tmp_path/'f.png'],'test',{},CFG)
    blocks=body['messages'][-1]['content']
    index=next(i for i,b in enumerate(blocks)if b['type']=='image_url')
    assert blocks[index-1]['text']=='Saved screenshot f (image_index 0):'


def test_summary_route_preserves_early_evidence_before_live_compaction(tmp_path,monkeypatch):
    req=request();req['visual_evidence']=[]
    req['session']['captures']=[dict(id=fid,image=f'{fid}.png',at_ms=10)for fid in ['before','after']]
    req['session']['live_topics']=[dict(id='old',title='Hero',summary='Problem then success',frame_ids=['after'])]
    req['session']['notes'][-1]['history']=[dict(before=dict(frame_id='before'))]
    for fid in ['before','after']:Image.new('RGB',(40,20),'red').save(tmp_path/f'{fid}.png')
    source=tmp_path/'request.json';source.write_text(json.dumps(req))
    def remote(r,images,*a,**kw):
        assert [p.stem for p in images]==['before','after']
        assert r['_wire_context']['preliminary_topic_outline'][0]['earlier_frame_ids']==['before']
        assert 'history' not in json.dumps(r['_wire_context'])
        return response(report(['before']))
    monkeypatch.setattr(agent,'run_remote',remote)
    value=agent.run(source,config=CFG)
    assert value['final_report']['items'][0]['frame_ids']==['before']


