"""Explicit live semantic check. Generated text only; no screen or microphone access."""
import json
import time
from pathlib import Path
from agent import run
from review_config import ROOT


def main():
    folder = ROOT / '.pulse' / f'conversation-live-check-{int(time.time())}'
    folder.mkdir(parents=True)
    question = dict(id='palette-question', at_ms=100, updated_at_ms=100, author='Agent',
                    kind='Question', question_type='choice', text='Blue or orange for the launch poster?', resolved=False,
                    answer='', answer_note_ids=[], source_note_ids=[], frame_ids=[], frame_id=None)
    notes = [question]
    for index, (text, expected) in enumerate([
        ("Blue, let's go with that.", 'blue'),
        ("Actually, let's use orange for the launch poster instead.", 'orange'),
    ]):
        # The revision arrives well after the original answer and unrelated feedback.
        if index:
            notes.extend(dict(id=f'other-{i}', at_ms=600+i, author='You', kind='Idea',
                              text='The footer spacing looks fine.') for i in range(24))
        source = dict(id=f'speech-{index}', at_ms=500+500*index, author='You', kind='Idea', text=text)
        notes.append(source)
        request = dict(mode='reply', current_turn_note_ids=[source['id']], current_turn_stroke_ids=[],
                       interaction_context=None, response_to=None, visual_evidence=[],
                       session=dict(notes=notes, captures=[], transcript=[], agent_updates=[],
                                    quick_summary='Reviewing the launch poster and footer.'))
        path = folder / f'turn-{index}.json'
        path.write_text(json.dumps(request), encoding='utf-8')
        value = run(path)
        (folder / f'turn-{index}.result.json').write_text(json.dumps(value, indent=2), encoding='utf-8')
        answers = [a for a in value['question_answers'] if a['question_id'] == question['id']]
        assert len(answers) == 1 and expected in answers[0]['answer'].lower() and answers[0]['resolved'], value
        assert answers[0]['source_note_ids'] == [source['id']], value
        assert value['intervention'] == 'none' and not value['message'], value
        decision = answers[0]['decision']
        assert decision and expected in decision['text'].lower(), value
        assert not [o for o in value['observations'] if o['kind']=='Decision'], value
        if index:
            assert decision['item_id'] == 'palette-decision', value
        else:
            question.update(answer=answers[0]['answer'], resolved=True,
                            decision_item_id='palette-decision',answer_note_ids=[source['id']], updated_at_ms=550)
            notes.append(dict(decision, id='palette-decision',kind='Decision', at_ms=550,updated_at_ms=550, author='Agent'))
        print(json.dumps(dict(check='revision' if index else 'immediate answer',
                              matched_without_focus=True, answer=answers[0]['answer'],
                              decision=decision['text'], metrics=value['metrics'])))
    print(f'Generated-only conversation checks saved in {folder}')


if __name__ == '__main__':
    main()
