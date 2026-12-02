import copy
import pytest
import agent,organizer,live_organizer,review_context,topic_tracker
from test_organizer import request


def candidate():
    return dict(question='What should the price be?',subject='Solo tier price',question_type='fact',
                evidence=[dict(note_id='u',quote='use orange.')])


def test_live_contract_removes_question_ownership_and_global_cleanup():
    schema=live_organizer.schema(agent.ORGANIZER_SCHEMA)
    assert 'Question' not in schema['properties']['operations']['items']['properties']['kind']['enum']
    assert schema['properties']['question_answers']['maxItems']==0
    assert schema['properties']['clarification_candidates']['maxItems']==0
    assert len(live_organizer.INSTRUCTIONS)<6500  # Bound the expanded conversational policy.


def test_candidate_provenance_binds_compact_sources_and_rejects_old_or_invented_words():
    req=request();v=dict(clarification_candidates=[candidate()])
    assert live_organizer.compile_hints(v,req)[0]['source_note_ids']==['u']
    with pytest.raises(ValueError):live_organizer.compile_hints(v,dict(req,current_turn_note_ids=[]))
    v['clarification_candidates'][0]['evidence'][0]['quote']='invented'
    with pytest.raises(ValueError):live_organizer.compile_hints(v,req)
    v=review_context.bind_source_words(dict(clarification_candidates=[dict(candidate(),evidence=[dict(note_id='u')])]),req)
    assert live_organizer.compile_hints(v,req)[0]['evidence'][0]['quote']==req['session']['notes'][0]['text']


def test_fast_hint_context_is_small_and_expires_independently_of_speech():
    hint=dict(question='q'*500,subject='s'*500,source_quote='w'*2000,source_at_ms=30000,internal='no')
    c=topic_tracker.context(dict(at_ms=45000,organizer_hint=hint))
    assert sum(len(v) for v in c['organizer_hint'].values())==580
    assert 'internal' not in c['organizer_hint']
    assert topic_tracker.context(dict(at_ms=50001,organizer_hint=hint))['organizer_hint'] is None


def test_brief_agent_cannot_author_conversation_questions(tmp_path,monkeypatch):
    import json
    req=request();req.update(mode='reply',conversation_owner='fast',visual_evidence=[])
    path=tmp_path/'request.json';path.write_text(json.dumps(req))
    def remote(*args,**kwargs):
        return dict(operations=[],question_answers=[],clarification_candidates=[candidate()],
                    intervention='none',message='')
    monkeypatch.setattr(agent,'run_remote',remote)
    value=agent.run(path,config=dict(model='test',providers=[],zdr=True,visual_pipeline=False))
    assert value['live_collection'] and not value['clarification_hints']
    assert not value['observations'] and not value['question_answers'] and value['message']==''




def test_update_on_disjoint_views_is_preserved_as_a_separate_candidate():
    from test_organizer import operation
    req=request();req['session']['notes'][2].update(frame_ids=['hero'],source_note_ids=['old'])
    op=operation();op.update(frame_ids=['footer'],frame_id='footer')
    result=live_organizer.preserve_uncertain_updates(dict(operations=[op]),req)
    assert result['operations'][0]['action']=='create' and result['operations'][0]['item_id'] is None
    assert result['deferred_identity'][0]['original_id']=='i'
    op['frame_ids']=['hero'];op['frame_id']='hero'
    result=live_organizer.preserve_uncertain_updates(dict(operations=[op]),req)
    assert result['operations'][0]['item_id']=='i' and not result['deferred_identity']


def test_bad_optional_hint_does_not_discard_valid_live_items(tmp_path,monkeypatch):
    import json
    from test_organizer import operation
    req=request();req.update(mode='reply',conversation_owner='fast',visual_evidence=[])
    path=tmp_path/'request.json';path.write_text(json.dumps(req))
    def remote(*a,**k):
        hint=candidate();hint['evidence']=[dict(note_id='u',quote='invented')]
        op=operation();op.update(frame_ids=[],frame_id=None)
        return dict(operations=[op],question_answers=[],clarification_candidates=[hint],intervention='none',message='')
    monkeypatch.setattr(agent,'run_remote',remote)
    v=agent.run(path,config=dict(model='test',providers=[],zdr=True,visual_pipeline=False))
    assert len(v['observations'])==1 and not v['clarification_hints']


def test_duplicate_question_is_suppressed_even_when_fast_model_repeats_it():
    def remote(*a,**k):return dict(title='Pricing',detail='',transition='keep',question='What should the price be?',confidence=.95)
    v=topic_tracker.run(dict(allow_question=True,questions=[dict(id='q',text='What should the price be',answer='',resolved=False)]),
        call=remote,config=dict(visual_model='test',visual_providers=[]))
    assert v['question']==''


def test_cross_batch_followup_can_cite_recent_context_but_requires_fresh_trigger():
    req=dict(current_turn_note_ids=['fresh'], session=dict(notes=[
        dict(id='old',author='You',text='There are other things'),
        dict(id='fresh',author='You',text='that are missing here.')],
        transcript=[dict(note_id='old'),dict(note_id='fresh')]))
    value=dict(clarification_candidates=[dict(question='What else feels missing?',
        subject='Other concerns',question_type='clarification',evidence=[
            dict(note_id='old',quote='There are other things'),
            dict(note_id='fresh',quote='that are missing here.')])])
    hint=live_organizer.compile_hints(value,req)[0]
    assert hint['source_note_ids']==['old','fresh'] and hint['trigger_note_ids']==['fresh']
    value['clarification_candidates'][0]['evidence'].pop()
    with pytest.raises(ValueError,match='fresh'):
        live_organizer.compile_hints(value,req)


def test_recent_speech_connects_fragments_without_rewriting_original_words():
    import append_organizer
    req=dict(session=dict(notes=[dict(id='old',author='You',text='A few other things.'),
        dict(id='fresh',author='You',text='Are missing here.')],transcript=[
            dict(note_id='old',started_at_ms=1000,ended_at_ms=2000),
            dict(note_id='fresh',started_at_ms=2500,ended_at_ms=4000)]))
    rows=append_organizer.recent_speech(req)
    assert rows==[dict(note_ids=['old','fresh'],text='A few other things. Are missing here.',started_at_ms=1000,ended_at_ms=4000)]


def test_brief_schema_cannot_become_a_second_question_author():
    schema=live_organizer.schema(agent.ORGANIZER_SCHEMA)
    assert next(iter(schema['properties']))=='clarification_candidates'
    assert schema['properties']['clarification_candidates']['maxItems']==0
    assert schema['properties']['question_answers']['maxItems']==0
    assert 'Question' not in schema['properties']['operations']['items']['properties']['kind']['enum']
