"""Recover structured items from a saved review; apply separately with a dated backup."""
import copy
import json
import sys
import time
from pathlib import Path

from agent import run


def main():
    folder=Path(sys.argv[1]).resolve()
    session=json.loads((folder/'session.json').read_text(encoding='utf-8'))
    snapshot=copy.deepcopy(session)
    for t in snapshot.get('transcript',[]):
        t.pop('words',None)
    request={'mode':'reply','repair_history':True,'session':snapshot,
        'current_turn_note_ids':[n['id'] for n in session['notes'] if n['author']=='You'],
        'current_turn_stroke_ids':[], 'visual_evidence':[], 'selected_frame':None}
    path=folder/f'rebuild-brief-{int(time.time()*1000)}.json'
    path.write_text(json.dumps(request,ensure_ascii=False),encoding='utf-8')
    value=run(path)
    result=path.with_suffix('.result.json')
    result.write_text(json.dumps(value,ensure_ascii=False,indent=2),encoding='utf-8')
    print(json.dumps({'result':str(result),'observations':len(value['observations']),
        'answers':len(value['question_answers']),'metrics':value['metrics']},ensure_ascii=False))


if __name__=='__main__':
    main()
