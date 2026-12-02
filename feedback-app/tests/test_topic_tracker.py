import unittest
from topic_tracker import context, run, answer_patch


class TopicTests(unittest.TestCase):
    def test_recent_window_and_size_bound_preserve_latest_words(self):
        p = dict(at_ms=100000, speech=[
            dict(id=str(i), ended_at_ms=i*10000, text=str(i)*500) for i in range(11)],
            partial='now the pricing', current={'title': 'Hero'}, questions=[])
        c = context(p)
        self.assertEqual(c['recent_speech'][-1]['id'], '10')
        self.assertLessEqual(sum(len(s['text']) for s in c['recent_speech']), 1800)
        self.assertTrue(all(int(s['id'])>=7 for s in c['recent_speech']))
        self.assertEqual(c['current']['title'], 'Hero')

    def test_partial_and_old_speech_cannot_authorize_question(self):
        c = context(dict(at_ms=50000, speech=[dict(ended_at_ms=1,text='Old subject')],
                         partial='I think', allow_question=True))
        self.assertFalse(c['allow_question'])
        self.assertEqual(c['recent_speech'], [])

    def test_wire_never_contains_images_brief_or_arbitrary_native_fields(self):
        captured = {}
        def call(req, images, instructions, schema, **kwargs):
            captured.update(req=req, images=images, cfg=kwargs['config'])
            return dict(title='Hero buttons', detail='Simplifying the actions.', transition='keep',
                        confidence=.95, question='Which button should stay?')
        result = run(dict(partial='We should probably', allow_question=True, secret='no',
                          session={'captures':['no']}, brief='no'), call=call,
                     config=dict(visual_model='fast', visual_providers=['google-vertex'],zdr=True))
        self.assertEqual(result['question'], '')
        self.assertEqual(captured['images'], [])
        self.assertEqual(captured['cfg']['max_tokens'], 600)
        self.assertTrue(captured['cfg']['zdr'])
        self.assertNotIn('secret', captured['req']['_wire_context'])
        self.assertNotIn('brief', captured['req']['_wire_context'])

    def test_unconfident_response_cannot_ask(self):
        def call(*args, **kwargs):
            return dict(title='Buttons', detail='', transition='keep',confidence=.7,question='Which?')
        result=run({'allow_question':True},call=call,config=dict(visual_model='fast',visual_providers=[]))
        self.assertEqual(result['question'],'')

    def test_disable_makes_no_model_call(self):
        def unexpected(*args, **kwargs): self.fail('model called')
        self.assertTrue(run({},call=unexpected,config={'topic_tracker':False})['disabled'])

    def test_answer_requires_fresh_final_exact_words_and_known_question(self):
        p=dict(at_ms=5000,questions=[dict(id='q',text='Which button?',answer='',asked_at_ms=1000,updated_at_ms=7)],
               speech=[dict(id='u',text='Keep the bottom button.',ended_at_ms=4000)],fresh_speech_ids=['u'])
        v=dict(confidence=.95,answer=dict(question_id='q',answer='Keep the bottom button.',resolved=True,intent='choice',note_id='u',quote='bottom button'))
        a=answer_patch(v,p,context(p))[0]
        self.assertEqual(a['expected_updated_at_ms'],7)
        self.assertEqual(a['decision']['text'],'Keep the bottom button.')
        self.assertEqual(a['evidence'][0]['start'],9)
        for override in [dict(partial='Actually'),dict(fresh_speech_ids=[]),dict(questions=[])]:
            bad=dict(p,**override);self.assertEqual(answer_patch(v,bad,context(bad)),[])
        v['answer']['quote']='invented words';self.assertEqual(answer_patch(v,p,context(p)),[])

    def test_question_context_is_bounded_and_internal_versions_stay_local(self):
        c=context(dict(questions=[dict(id=str(i),text='q'*1000,answer='a'*1000,updated_at_ms=5) for i in range(20)]))
        self.assertEqual(len(c['recent_questions']),3)
        self.assertLessEqual(sum(len(q['text'])+len(q['answer']) for q in c['recent_questions']),1200)
        self.assertNotIn('updated_at_ms',c['recent_questions'][0])

    def test_later_correction_reopens_existing_decision_without_new_id(self):
        p=dict(at_ms=5000,questions=[dict(id='q',text='Which button?',answer='Top',resolved=True,asked_at_ms=1000,updated_at_ms=7,decision_item_id='d',decision_updated_at_ms=8)],
               speech=[dict(id='u',text='Actually I am not sure anymore.',ended_at_ms=4000)],fresh_speech_ids=['u'])
        v=dict(confidence=.95,answer=dict(question_id='q',answer='',resolved=True,intent='reopen',note_id='u',quote='not sure anymore'))
        a=answer_patch(v,p,context(p))[0]
        assert not a['resolved'] and a['decision']['reopen']
        assert a['decision']['item_id']=='d' and a['decision']['expected_updated_at_ms']==8


if __name__ == '__main__': unittest.main()
