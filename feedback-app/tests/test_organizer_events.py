"""Temporal/spatial evidence and append-only restart invariants; no API calls."""
import copy
import json

import organizer_events as events


def event():
    return dict(mode='reply',current_turn_note_ids=['s'],
        new_sources=[dict(id='s',text='Move this button, not the other one.',started_at_ms=1000,ended_at_ms=2000,frame_id='f')],
        new_screens=[dict(id='f',at_ms=900,window='Prototype',size=[1000,800])],
        new_visual_findings=[dict(frame_id='f',analysis=dict(scene='Two buttons',elements=[dict(label='Save',rect=[.1,.1,.2,.2])],uncertain=False))],
        visual_timeline=[dict(note_id='s',screenshots=[dict(frame_id='f',at_ms=900,observed_until_ms=2100)])],
        recent_speech=[dict(note_ids=['s'],text='Move this button, not the other one.')],
        attached_frame_ids=['f'],allow_visual_requests=True)


def test_sources_and_visual_facts_are_unmodified_and_relationships_appear_once():
    v=event();state={};result=events.consolidate(v,state)
    assert result['new_sources']==v['new_sources']
    assert result['frames'][0]['analysis']==v['new_visual_findings'][0]['analysis']
    assert result['frames'][0]['observed_until_ms']==2100
    assert result['recent_source_ids']==['s']
    assert not {'recent_speech','grounding','visual_timeline','new_screens','new_visual_findings'}&result.keys()
    assert 'frame_links' not in result


def test_transient_frame_and_late_link_survive_a_restart_without_repeating_words():
    state={};events.consolidate(event(),state)
    state=json.loads(json.dumps(state))
    later=event();later['new_sources']=[];later['new_visual_findings']=[]
    later['new_screens']=[dict(id='menu',at_ms=1300,window='Prototype')]
    later['visual_timeline'][0]['screenshots'].append(dict(frame_id='menu',at_ms=1300,observed_until_ms=1600))
    result=events.consolidate(later,state)
    assert result['new_sources']==[]
    assert result['frame_links']==[dict(note_id='s',frame_ids=['menu'])]
    assert next(f for f in result['frames'] if f['id']=='menu')['observed_until_ms']==1600
    repeated=events.consolidate(later,state)
    assert 'frame_links' not in repeated and 'frames' not in repeated


def test_drawing_arrow_tip_timing_and_competing_controls_remain_exact():
    v=event();controls=[dict(name='Save',role='button',element_index=i,rect_normalized=[i/10,.1,i/10+.05,.2])for i in [1,3]]
    hint=dict(source='arrow_tip',stroke_id='mark',started_at_ms=1100,completed_at_ms=1500,
        rect_normalized=[.1,.1,.3,.2],point_normalized=[.3,.2],
        overlapping_speech_note_ids=['s'],candidate_elements=controls)
    v['grounding']=dict(frames=[dict(frame_id='f',spatial_hints=[hint],accessibility_status='UIA captured')])
    row=events.consolidate(v,{})['pointing'][0]
    assert all(row[k]==val for k,val in hint.items())


def test_cursor_deduplication_requires_equal_position_and_candidate_controls():
    v=event();cursor=dict(source='sampled_cursor',point_normalized=[.2,.3],candidate_elements=[])
    duplicate=dict(cursor,source='note_anchor',note_id='s')
    distinct=dict(duplicate,point_normalized=[.21,.3])
    competing=dict(duplicate,candidate_elements=[dict(name='Other button')])
    v['grounding']=dict(frames=[dict(frame_id='f',spatial_hints=[cursor,duplicate,distinct,competing])])
    rows=events.consolidate(v,{})['pointing']
    assert len(rows)==3
    assert any(r.get('candidate_elements')for r in rows)


def test_error_withdraws_old_analysis_and_success_clears_error():
    v=event();state={};events.consolidate(v,state)
    v['new_sources']=[];v['new_screens']=[]
    v['new_visual_findings']=[dict(frame_id='f',error='Unreadable screen')]
    broken=events.consolidate(v,state)['frames'][0]
    assert broken['analysis'] is None and broken['error']=='Unreadable screen'
    v['new_visual_findings']=event()['new_visual_findings']
    recovered=events.consolidate(v,state)['frames'][0]
    assert recovered['error'] is None and recovered['analysis']['scene']=='Two buttons'


def test_focus_uses_known_id_but_retains_text_for_a_previously_unseen_item():
    v=event();opened=dict(note_id='q',text='Which button?',frame_id='f')
    v['grounding']=dict(opened_item=opened)
    assert events.consolidate(v,{})['opened_item']==opened
    assert events.consolidate(v,{},['q'])['opened_item']==dict(note_id='q',frame_id='f')


def test_prepare_persists_consolidation_state_without_changing_sent_prefix():
    import append_organizer as append
    request=dict(mode='reply',current_turn_note_ids=['s'],session=dict(notes=[dict(id='s',author='You',text='Keep this.')],
        captures=[dict(id='f',at_ms=1000,window='Prototype',size=[1000,800])],transcript=[]),organizer_context=dict(items=[]))
    state=append.initial('test');state,wire=append.prepare(request,state)
    assert wire['frames'][0]['id']=='f'
    state['messages']=[dict(role='user',content=[dict(type='text',text=json.dumps(wire))])];state['pending']=True
    prefix=copy.deepcopy(state['messages'])
    resumed=json.loads(json.dumps(state));resumed,next_wire=append.prepare(request,resumed)
    assert resumed['messages'][:1]==prefix
    assert next_wire['new_sources']==[] and 'frames' not in next_wire
