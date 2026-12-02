"""Semantic navigation boundary and append-only source integrity. No network."""
import copy
import pytest
import review_dialogue as dialogue
import review_handover as handover
import append_organizer as organizer

CFG=dict(visual_model='fixture',visual_providers=['fixture'],zdr=True)

def guided():
    return dict(scenarios=[dict(id='invite-confirmation',title='Confirmation after editing the recipient',
        change_ids=['invite-flow']),dict(id='annual-trial',title='Annual billing clarity',change_ids=['pricing'])],
        changes=[dict(id='invite-flow',title='Invite collaborators'),dict(id='pricing',title='Annual pricing')],
        current_script_id='annual-trial',revision=2,handled_source_ids=[])

def packet(text='Show me the next thing.'):
    return dict(speech=[dict(id='s1',text=text)],fresh_speech_ids=['s1'],partial='',questions=[],
        questions_permitted=False,guided_review=guided())

def command(action='next',target=None,quote='Show me the next thing.'):
    return dict(action=action,target_id=target,note_id='s1',quote=quote)

def test_navigation_reuses_completed_dialogue_and_does_not_require_question_permission():
    seen={}
    def call(req,images,prompt,schema,**kwargs):
        seen.update(req=req,images=images,schema=schema)
        return dict(answer=None,question=None,navigation=command())
    value=dialogue.run(packet(),call=call,config=CFG)
    assert value['navigation']['action']=='next'
    assert not value['clarification_hints'] and not seen['images']
    assert set(seen['schema']['properties'])=={'answer','question','navigation'}
    assert seen['req']['_wire_context']['guided_review']['current_script_id']=='annual-trial'
    assert set(dialogue.SCHEMA['properties'])=={'answer','question'}

@pytest.mark.parametrize('edit',[lambda n:n.update(target_id='arbitrary-url'),
    lambda n:n.update(action='execute'),lambda n:n.update(note_id='old'),
    lambda n:n.update(quote='invented words'),lambda n:n.update(action='show',target_id=None)])
def test_unknown_destinations_and_unverifiable_commands_fail_locally(edit):
    nav=command();edit(nav)
    with pytest.raises(ValueError):dialogue.navigation_patch(dict(navigation=nav),dialogue.context(packet()))

def test_named_change_and_mixed_feedback_keep_exact_command_span():
    text='The confirmation needs to clear. Go back to the invitation flow.'
    nav=command('show','invite-flow','Go back to the invitation flow.')
    assert dialogue.navigation_patch(dict(navigation=nav),dialogue.context(packet(text)))==nav
    p=packet(text);p['guided_review']['handled_source_ids']=['s1']
    with pytest.raises(ValueError):dialogue.navigation_patch(dict(navigation=nav),dialogue.context(p))

def test_partials_do_not_navigate_and_nonguided_reviews_keep_existing_contract():
    def unexpected(*args,**kwargs):raise AssertionError('Unexpected paid call')
    assert dialogue.run(dict(packet(),partial='Show me'),call=unexpected,config=CFG)['skipped']
    p=packet();del p['guided_review']
    assert dialogue.run(p,call=unexpected,config=CFG)['skipped']

def test_control_annotations_are_append_only_and_do_not_erase_mixed_feedback():
    text='The confirmation needs to clear. Go back to the invitation flow.'
    plan=dict(handover=dict(build_id='v1',changes=[]),selected_change_ids=[])
    source=dict(id='s1',author='You',at_ms=100,text=text)
    session=dict(notes=[source],captures=[],transcript=[],review_plan=plan)
    req=dict(mode='reply',session=session,current_turn_note_ids=['s1'],organizer_context=dict(items=[]))
    state,wire=organizer.prepare(req,organizer.initial('nav'))
    assert wire['new_sources'][0]['text']==text
    before=copy.deepcopy(state['messages'])
    event=dict(note_id='s1',quote='Go back to the invitation flow.',action='show',target_id='invite-flow',status='completed')
    session['review_navigation_events']=[event]
    after,wire=organizer.prepare(req,state)
    assert wire['session_control_updates']==[event] and after['messages']==before
    assert 'session_control_updates' not in organizer.prepare(req,after)[1]
    assert handover.sources(session)[0]['text']==text
    assert handover.sources(session)[0]['navigation_controls']==[event]
