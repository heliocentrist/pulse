"""Offline routing checks; no real images, credentials, or network calls."""
import copy
import json
from pathlib import Path
import pytest
import agent
import visual_context as visual
from test_partner import response

CONFIG=dict(model='reviewer',providers=['safe'],zdr=True,visual_model='observer',visual_providers=['safe'])


def request(tmp_path, annotated=False):
    for name,data in [('old',b'old pixels'),('marked',b'pixels with red mark'),('new',b'new pixels')]:
        (tmp_path/f'{name}.png').write_bytes(data)
    return dict(mode='reply',current_turn_note_ids=['speech'],current_turn_stroke_ids=['stroke'] if annotated else [],
        visual_evidence=[dict(frame_id='old',image='marked.png' if annotated else 'old.png',annotated=annotated,stroke_ids=['stroke'] if annotated else []),
                         dict(frame_id='new',image='new.png',annotated=False)],
        session=dict(notes=[dict(id='speech',author='You',kind='Change',at_ms=30,text='Make the save button bigger.',frame_id='old')],
            captures=[dict(id='old',image='old.png',at_ms=10,size=[1920,1080],elements=[{'name':'unrelated browser bookmark'}]),
                      dict(id='new',image='new.png',at_ms=20,size=[1920,1080],elements=[])],
            transcript=[dict(note_id='speech',started_at_ms=10,ended_at_ms=30,words=[dict(text='Make',started_at_ms=10)],visual_frames=['old'])],
            strokes=[dict(id='stroke',frame_id='old',points=[[.2,.4],[.3,.5]],started_at_ms=10,completed_at_ms=20)]))


def scene(uncertain=False):
    return dict(scene='A Save button in an invitation form.',elements=[dict(label='Save',rect=[200,400,300,500])],
                annotations=[],uncertain=uncertain,metrics={'usage':{'cost':.001}},model='observer')


class Calls:
    def __init__(self, answers=None, fail=False):
        self.seen=[];self.answers=list(answers or [response()]);self.fail=fail
    def __call__(self,req,images,instructions,schema,**kw):
        self.seen.append((copy.deepcopy(req),[p.name for p in images],kw['config']['model']))
        if kw['config']['model']=='observer':
            if self.fail: raise ValueError('unavailable')
            return scene()
        return dict(self.answers.pop(0),metrics={'usage':{'cost':.002}},model='reviewer')


def run(req,tmp_path,calls):
    req['known_frame_ids']=[c['id'] for c in req['session']['captures']]
    return visual.run(req,tmp_path,agent.INSTRUCTIONS,agent.SCHEMA,CONFIG,lambda _:None,call=calls)


def test_quiet_feedback_uses_visual_findings_without_uploading_images_to_reviewer(tmp_path):
    calls=Calls();req=request(tmp_path)
    result=run(req,tmp_path,calls)
    received,images,_=calls.seen[-1]
    assert images==[]
    assert received['visual_findings'][0]['analysis']['elements'][0]['label']=='Save'
    assert received['visual_findings'][0]['analysis']['elements'][0]['rect']==[.2,.4,.3,.5]
    assert received['session']['transcript'][0]['started_at_ms']==10
    assert 'words' not in received['session']['transcript'][0]
    assert 'elements' not in received['session']['captures'][0]
    assert 'points' not in received['session']['strokes'][0]
    assert req['session']['transcript'][0]['words']  # local source remains intact
    assert result['visual_routing']['cost']==pytest.approx(.004)


def test_current_marked_evidence_beats_the_newest_frame(tmp_path):
    calls=Calls();req=request(tmp_path,True)
    result=run(req,tmp_path,calls)
    assert calls.seen[-1][1]==['marked.png']
    assert result['visual_routing']['initial_frames']==['old']


def test_cached_pixels_are_reused_but_changed_marks_invalidate_them(tmp_path):
    req=request(tmp_path)
    first=Calls();run(req,tmp_path,first)
    second=Calls();result=run(req,tmp_path,second)
    assert len(second.seen)==1 and result['visual_routing']['cache_hits']==2
    (tmp_path/'old.png').write_bytes(b'changed red drawing')
    third=Calls();result=run(req,tmp_path,third)
    assert result['visual_routing']['observer_calls']==1
    assert result['visual_routing']['cache_hits']==1


def test_identical_pixels_with_distinct_frame_ids_are_analyzed_once_with_correct_ids(tmp_path):
    req=request(tmp_path)
    (tmp_path/'new.png').write_bytes((tmp_path/'old.png').read_bytes())
    calls=Calls();result=run(req,tmp_path,calls)
    assert result['visual_routing']['observer_calls']==1
    assert {f['frame_id'] for f in result['visual_routing']['findings']}=={'old','new'}


def test_reviewer_can_retrieve_an_original_and_only_final_patch_is_returned(tmp_path):
    calls=Calls([response(visual_requests=['old'],message='',intervention='none'),response(message='The red mark points at Save.',intervention='answer')])
    result=run(request(tmp_path),tmp_path,calls)
    assert calls.seen[-2][1]==[]
    assert calls.seen[-1][1]==['old.png']
    assert calls.seen[-1][0]['allow_visual_requests'] is False
    assert result['message']=='The red mark points at Save.'
    assert result['visual_routing']['reviewer_image_requests']==1
    assert result['visual_routing']['cost']==pytest.approx(.006)


def test_failed_observer_falls_back_to_original_pixels_without_switching_provider(tmp_path):
    calls=Calls(fail=True)
    result=run(request(tmp_path),tmp_path,calls)
    assert len(calls.seen[-1][1])==2
    assert result['visual_routing']['observer_failures']==2


def test_invalid_paths_and_unbounded_retrieval_fail_closed(tmp_path):
    req=request(tmp_path);req['visual_evidence'][0]['image']='../outside.png'
    with pytest.raises(ValueError): run(req,tmp_path,Calls())
    req=request(tmp_path)
    with pytest.raises(ValueError): run(req,tmp_path,Calls([response(visual_requests=['unknown'])]))
    with pytest.raises(ValueError): run(req,tmp_path,Calls([response(visual_requests=['old']),response(visual_requests=['new'])]))


def test_summary_keeps_all_items_and_source_text(tmp_path):
    req=request(tmp_path);req['mode']='summary'
    req['session']['notes'] += [dict(id=f'item-{i}',author='Agent',kind='Change',text=f'Change {i}') for i in range(24)]
    req['session']['notes'].append(dict(id='q',author='Agent',kind='Question',text='Which one?',answer='Save',resolved=True))
    assert len(visual.slim(req)['session']['notes'])==26
    assert visual.slim(req)['session']['notes'][-1]['answer']=='Save'


def test_bad_element_box_is_omitted_without_losing_usable_scene_or_reanalyzing_pixels(tmp_path):
    req=request(tmp_path)
    calls=Calls()
    original=calls.__call__
    def bad(req,images,instructions,schema,**kw):
        result=original(req,images,instructions,schema,**kw)
        if kw['config']['model']=='observer': result['elements'][0]['rect']=[400,200,100,900]
        return result
    result=run(req,tmp_path,bad)
    assert result['visual_routing']['observer_failures']==0
    assert result['visual_routing']['cost']==pytest.approx(.004)
    assert result['visual_routing']['cost_complete']
    assert all(f['analysis']['elements'][0]['rect'] is None for f in result['visual_routing']['findings'])
    cached=run(req,tmp_path,Calls())
    assert cached['visual_routing']['observer_calls']==0
    assert cached['visual_routing']['cache_hits']==2


def test_instruction_cache_is_explicit_and_does_not_cache_user_evidence():
    import openrouter_partner as partner
    config=dict(CONFIG,model='anthropic/claude-haiku-5.5',cache_instructions=True)
    req=dict(mode='summary',session=dict(notes=[dict(text='private source words')]))
    payload=partner.body(req,[],'static review instructions',agent.SCHEMA,config)
    assert payload['messages'][0]['content']==[dict(type='text',text='static review instructions',cache_control=dict(type='ephemeral'))]
    assert 'private source words' not in json.dumps(payload['messages'][0])
    assert payload['provider']['zdr'] and payload['provider']['data_collection']=='deny'


def test_retrieval_drafts_do_not_flash_a_question_or_answer():
    from openrouter_partner import conversational_preview
    pending='{"visual_requests":["old"],"question_answers":[],"intervention":"answer","message":"Maybe'
    assert conversational_preview(pending,False,True)==''
    ready='{"visual_requests":[],"question_answers":[],"intervention":"answer","message":"The Save button'
    assert conversational_preview(ready,False,True)=='The Save button'
