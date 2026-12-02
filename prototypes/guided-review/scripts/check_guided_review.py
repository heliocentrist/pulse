"""Generated-only end-to-end attribution check against the real prepared browser demo."""
import os,sys
from pathlib import Path
ROOT=Path(__file__).resolve().parents[3]
sys.path.insert(0,str(ROOT/'feedback-app/scripts'))
os.environ['PULSE_GUIDED_REVIEW']='1'
import argparse,copy,json,time
from pathlib import Path
import review_handover as r

def main():
    p=argparse.ArgumentParser();p.add_argument('plan',type=Path);p.add_argument('output',type=Path);a=p.parse_args()
    plan=r.read(a.plan);out=a.output;out.mkdir(parents=True,exist_ok=True)
    session=dict(version=1,started_at_ms=round(time.time()*1000),recording_started=True,notes=[],transcript=[],captures=[],strokes=[],
        review_plan=plan,review_context_events=[],ended_at_ms=None,final_report={})
    def note(text):
        stamp=round(time.time()*1000);sid='source-'+str(len(session['notes'])+1)
        session['notes'].append(dict(id=sid,author='You',text=text,at_ms=stamp,frame_id=None))
        return sid
    def context(browser,s):
        state=browser.observe();state.update(script_id=s['id'],change_ids=s['change_ids'],observed_until_ms=round(time.time()*1000)+1000)
        if session['review_context_events']:session['review_context_events'][-1]['observed_until_ms']=state['at_ms']-1
        session['review_context_events'].append(state)
    with r.Preview(plan['handover'])as browser:
        invitation=next(s for s in plan['scripts']if s['change_ids']==['invite-flow'])
        annual=next(s for s in plan['scripts']if s['change_ids']==['annual-pricing'])
        for action in invitation['steps']:browser.action(action)
        context(browser,invitation)
        one=note('Make the invitation confirmation name the recipient and role. It should clearly say they still need to accept.')
        for action in annual['steps']:browser.action(action)
        context(browser,annual)
        two=note('On annual pricing, make the total annual charge more prominent than the monthly equivalent.')
        three=note('Going back to the invitation confirmation: also clear that old success message when I edit the email address.')
        four=note('Across both the invitation and pricing views, use the same spacing between the explanation and its primary action.')
        five=note('Separate future idea, not part of either of these changes: let workspace owners export an audit log.')
    session['ended_at_ms']=round(time.time()*1000)
    r.write(out/'session.json',session)
    result=r.export(out,backend="codex")
    def matching(sid):return [x for x in result['items']if sid in x['source_ids']]
    assert any(x['change_ids']==['invite-flow']for x in matching(one)),matching(one)
    assert any(x['change_ids']==['annual-pricing']for x in matching(two)),matching(two)
    assert any(x['change_ids']==['invite-flow']for x in matching(three)),matching(three)
    assert any(x['scope']=='cross_cutting'and set(x['change_ids'])=={'invite-flow','annual-pricing'}for x in matching(four)),matching(four)
    assert any(x['scope']=='new_work'and not x['change_ids']for x in matching(five)),matching(five)
    packets=list((out/'implementation-handoff').glob('agent-*.json'))
    assert len(packets)==2
    check=dict(passed=True,source_count=5,feedback_items=len(result['items']),agent_packets=len(packets),
        checks=['invitation','pricing','reference back while on another page','shared feedback','unrelated new work'])
    r.write(out/'check.json',check);print(json.dumps(check))

if __name__=='__main__':main()
