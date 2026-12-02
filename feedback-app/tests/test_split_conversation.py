"""Independent topic/QA contracts and evidence integrity; no external requests."""
import copy
import json

import pytest
import topic_detector as topic
import review_dialogue as dialogue

CFG=dict(visual_model='fixture',visual_providers=['fixture'],zdr=True)


def test_old_final_is_background_not_current_focus_after_speech_pause():
    wire=topic.context(dict(at_ms=50000,current={'title':'Token budget'},
        speech=[dict(text='Token budget',ended_at_ms=30000)],partial='Now inspect command output'))
    assert wire['focus']==[] and wire['context']==['Token budget']
    assert wire['unfinished']=='Now inspect command output'


def test_topic_contract_is_one_field_and_never_sends_qa_state():
    assert set(topic.SCHEMA['properties'])=={'topic'}
    assert len(topic.INSTRUCTIONS)<500
    assert len(json.dumps(topic.SCHEMA))<150
    seen={}
    def call(req,images,prompt,schema,**kw):
        seen.update(req=req,images=images,schema=schema)
        return {'topic':'Pricing'}
    result=topic.run(dict(at_ms=5000,current={'title':'Hero'},partial='Now the pricing',
        questions=[{'id':'private-question'}],organizer_hint={'question':'private-hint'},
        speech=[dict(id='s1',text='The hero is fine',ended_at_ms=4000)]),call=call,config=CFG)
    wire=seen['req']['_wire_context']
    assert set(wire)=={'previous','context','focus','unfinished'}
    assert 'private'not in json.dumps(wire) and not seen['images']
    assert result['title']=='Pricing'and result['transition']=='switch'
    assert result['question_answers']==[]


def packet():
    return dict(at_ms=5000,questions=[dict(id='q',text='Which button?',subject='Footer CTA',
        answer='',resolved=False,asked_at_ms=1000,updated_at_ms=7)],
        speech=[dict(id='u',text='Keep the bottom button.',ended_at_ms=4000)],
        fresh_speech_ids=['u'],allow_question=True)


def test_partials_and_idle_never_call_conversation_model():
    def unexpected(*a,**k):raise AssertionError('Model called')
    assert dialogue.run(dict(packet(),partial='Keep the bottom'),call=unexpected,config=CFG)['skipped']
    assert dialogue.run(dict(packet(),fresh_speech_ids=[]),call=unexpected,config=CFG)['skipped']


def test_answer_has_own_confidence_and_updates_original_version():
    p=packet()
    def call(*a,**kw):
        return dict(question=None,answer=dict(question_id='q',answer='Keep the bottom button.',
            resolved=True,intent='choice',note_id='u',quote='bottom button',confidence=.96))
    value=dialogue.run(p,call=call,config=CFG)
    assert not value['question']
    patch=value['question_answers'][0]
    assert patch['question_id']=='q'and patch['expected_updated_at_ms']==7
    assert patch['decision']['text']=='Keep the bottom button.'
    assert patch['evidence'][0]['start']==9
    bad=copy.deepcopy(p);bad['fresh_speech_ids']=[]
    assert dialogue.run(bad,call=call,config=CFG)['skipped']


def test_answer_abstention_is_null_and_exact_evidence_remains_required():
    assert 'confidence' not in dialogue.ANSWER['properties']
    p=packet()
    def call(*a,**kw):return dict(question=None,answer=dict(question_id='q',answer='Keep the bottom button.',
        resolved=True,intent='choice',note_id='u',quote='bottom button'))
    assert dialogue.run(p,call=call,config=CFG)['question_answers']
    bad=copy.deepcopy(p);bad['speech'][0]['text']='This illustration looks great.'
    assert not dialogue.run(bad,call=call,config=CFG)['question_answers']
    def quiet(*a,**kw):return dict(answer=None,question=None)
    assert not dialogue.run(p,call=quiet,config=CFG)['question_answers']


def test_all_open_questions_and_matching_old_answer_survive_selection():
    p=packet();p['questions']=[dict(id=str(i),text='Other question',answer='Top',resolved=True,
        subject='Other')for i in range(12)]
    p['questions']+=[dict(id='old-open',text='Which button?',subject='Footer CTA',resolved=False)]
    p['questions']+=[dict(id='old-answer',text='Which button?',answer='Bottom button',subject='CTA',resolved=True)]
    ids={q['id']for q in dialogue.context(p)['questions']}
    assert {'old-open','old-answer'}<=ids


def test_fresh_long_source_is_not_cut_and_internal_versions_stay_local():
    p=packet();p['speech'][0]['text']='process creates agents ' * 300
    wire=dialogue.context(p)
    assert wire['speech'][0]['text']==p['speech'][0]['text']
    assert 'updated_at_ms'not in wire['questions'][0]
    assert wire['questions'][0]['subject']=='Footer CTA'


def test_only_compact_conversation_can_ask_and_requires_fresh_sources():
    assert set(dialogue.SCHEMA['properties']) == {'answer','question'}
    p=packet()
    def call(*a,**k):
        return dict(question=dict(text='What should visitors get?',subject='CTA',kind='clarification',source_ids=['u']),answer=None)
    value=dialogue.run(p,call=call,config=CFG)
    assert value['clarification_hints'][0]['trigger_note_ids']==['u']
    def bad(*a,**k):return dict(question=dict(text='Guess?',subject='CTA',kind='clarification',source_ids=['unknown']),answer=None)
    with pytest.raises(ValueError):dialogue.run(p,call=bad,config=CFG)


def test_accepted_clarifications_and_answer_sources_are_appended_as_state_deltas():
    import append_organizer as append
    state=append.initial('test')
    source=dict(id='u',author='You',text='Keep the bottom button.')
    req=dict(mode='reply',current_turn_note_ids=['u'],session=dict(notes=[source],captures=[],transcript=[]),
             organizer_context=dict(items=[]))
    state,_=append.prepare(req,state);state['pending']=True
    req['queued_clarifications']=[dict(id=1,question='Which footer button?',subject='Footer')]
    state,_=append.prepare(req,state)
    queued=json.loads(state['messages'][-1]['content'][0]['text'])['accepted_delta']['queued_clarifications']
    assert queued['upsert'][0]['id']==1
    state['pending']=True
    req['queued_clarifications']=[]
    req['organizer_context']['items']=[dict(id='q',kind='Question',text='Which footer button?',answer='Bottom',answer_note_ids=['u'],resolved=True)]
    state,_=append.prepare(req,state)
    delta=json.loads(state['messages'][-1]['content'][0]['text'])['accepted_delta']
    assert delta['queued_clarifications']['removed']==['1']
    assert delta['upsert'][0]['answer_note_ids']==['u']


def test_no_questions_and_budget_blocked_skips_paid_call():
    p=packet();p['questions']=[];p['questions_permitted']=False
    def unexpected(*a,**k):raise AssertionError('No question can be answered')
    assert dialogue.run(p,call=unexpected,config=CFG)['skipped']


def test_old_answers_are_available_even_without_shared_words():
    p=packet();p['questions']=[dict(id=str(i),text='Different wording',answer='Previous choice',resolved=True) for i in range(40)]
    assert len(dialogue.context(p)['questions'])==40


def test_topic_window_includes_connected_speech_not_only_latest_fragment():
    p=dict(at_ms=40000,current=dict(title='CTA clarity'),partial='Right so I would',speech=[
        dict(id='a',text='Start for free does not tell me what I get.',ended_at_ms=28000),
        dict(id='b',text='We should make that offer clearer.',ended_at_ms=35000)])
    wire=topic.context(p)
    assert len(wire['focus'])==2 and wire['unfinished']=='Right so I would'
    assert 'offer clearer' in wire['focus'][1]


def test_acknowledging_an_answer_cannot_also_propose_a_question():
    p=packet()
    def call(*a,**kw):return dict(answer=dict(question_id='q',answer='Keep the bottom button.',resolved=True,intent='choice',note_id='u',quote='bottom button',confidence=.96),
        question=dict(text='Why?',subject='CTA',kind='clarification',source_ids=['u']))
    v=dialogue.run(p,call=call,config=CFG)
    assert v['question_answers'] and not v['clarification_hints']


def test_topic_focus_moves_on_while_older_subject_remains_context():
    p=dict(at_ms=50000,speech=[dict(text='These internal tags are unclear.',ended_at_ms=25000),
        dict(text='Now these cost screenshots do not explain the benefit.',ended_at_ms=49000)])
    wire=topic.context(p)
    assert wire['context']==['These internal tags are unclear.']
    assert wire['focus']==['Now these cost screenshots do not explain the benefit.']
