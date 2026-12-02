"""Generated-only, actual dialogue-model navigation check. No saved review data."""
import os,sys
from pathlib import Path
ROOT=Path(__file__).resolve().parents[3]
sys.path.insert(0,str(ROOT/'feedback-app/scripts'))
os.environ['PULSE_GUIDED_REVIEW']='1'
import argparse
import json
import statistics
import time
from pathlib import Path
import review_dialogue as dialogue
from review_config import options
sys.path.insert(0,str(ROOT/'prototypes/guided-review/tests'))
from test_guided_navigation import guided

CASES=[
    ('next','Show me the next thing.','next',None),
    ('named','Go back to the invitation flow.','show','invite-flow'),
    ('previous','Can we go back to what we were just looking at?','back',None),
    ('repeat','Show me that same situation again from the start.','repeat',None),
    ('pricing','Take me to annual billing.','show','pricing'),
    ('mixed','The confirmation needs to disappear when I edit the email. Okay, show me the next thing.','next',None),
    ('label','The button should say "show me the next thing".',None,None),
    ('product-behavior','Clicking cancel should go back to the invitation flow.',None,None),
    ('past','I went back to the invitation flow earlier and the confirmation was stale.',None,None),
    ('negation','Do not go to the next thing yet, I am still reviewing this.',None,None),
    ('cancel','Actually cancel that move, stay here.','stay',None),
    ('unknown','Show me the password reset flow.',None,None),
    ('move-on','Okay, let us move on.','next',None),
    ('hypothetical','If I say show me the next thing, I expect it to move on. I am explaining the behavior, not asking you to do that now.',None,None),
    ('followup','The invitation one.','show','invite-flow'),
]

def main():
    parser=argparse.ArgumentParser();parser.add_argument('--output',type=Path,required=True)
    parser.add_argument('--backend',choices=['codex','openrouter'],default='codex');args=parser.parse_args()
    cfg=options();cfg.update(backend=args.backend,topic_tracker=True,audit_path=str(args.output.with_suffix('.calls.jsonl')))
    rows=[]
    for name,text,action,target in CASES:
        p=dict(at_ms=10000,speech=[dict(id='u1',text=text,ended_at_ms=9000)],
            fresh_speech_ids=['u1'],questions=[],partial='',questions_permitted=True,guided_review=guided())
        if name=='followup':
            p['questions']=[dict(id='q1',text='Did you want the invitation flow or annual billing?',subject='Review destination',resolved=False,updated_at_ms=1)]
            p['speech'].insert(0,dict(id='old',text='Can we revisit one of the earlier changes?',ended_at_ms=7000))
        began=time.monotonic()
        try:
            result=dialogue.run(p,config=cfg);nav=result.get('navigation')or{}
            targets=[target]+[s['id']for s in guided()['scenarios']if target in s['change_ids']]
            # Explicitly staying is a safe realization of a negated move, just as
            # abstaining is. Both must leave the browser on its existing page.
            matched=nav.get('action')==action or (name=='negation' and nav.get('action')=='stay')
            passed=matched and (target is None or nav.get('target_id')in targets)
            row=dict(case=name,text=text,expected_action=action,expected_target=target,passed=passed,
                navigation=result.get('navigation'),answers=result.get('question_answers'),questions=result.get('clarification_hints'),metrics=result.get('metrics'))
        except Exception as e:row=dict(case=name,passed=False,error=str(e))
        row['elapsed_ms']=round((time.monotonic()-began)*1000);rows.append(row)
        print(json.dumps({k:row[k]for k in ('case','passed','elapsed_ms')}),flush=True)
        args.output.parent.mkdir(parents=True,exist_ok=True)
        args.output.write_text(json.dumps(dict(generated_only=True,backend=args.backend,rows=rows),indent=2),encoding='utf-8')
    print(json.dumps(dict(passed=sum(r['passed']for r in rows),total=len(rows),
        median_ms=statistics.median(r['elapsed_ms']for r in rows),max_ms=max(r['elapsed_ms']for r in rows))),flush=True)

if __name__=='__main__':main()
