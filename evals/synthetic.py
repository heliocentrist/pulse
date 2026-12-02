"""A portable, explicitly generated corpus; constructing it never invokes a model."""
import copy
import hashlib
import json
import shutil
from pathlib import Path


def generate(out, models):
    import append_organizer
    import organizer
    if out.exists():
        raise ValueError('Choose a new evaluation directory')
    source=Path(__file__).resolve().parents[1]/'examples/review-demo'
    frozen=out/'frozen'
    frozen.mkdir(parents=True)
    for name in ['session.json','team.png','pricing.png']:
        shutil.copy2(source/name,frozen/name)
    session=json.loads((frozen/'session.json').read_text(encoding='utf-8'))
    (frozen/'.organizer-conversation.json').write_text('{}',encoding='utf-8')
    cases=[]
    for ident,previous,context,focus in [
        ('switch','Invitation permissions',['The invitation flow is straightforward.'],['Now the annual price is difficult to understand.']),
        ('correction','Remove role guidance',['The help text takes space.'],['Actually keep the role explanation. Reduce the space around it instead.']),
        ('unclear','Annual billing',[],['Let me think about that for a moment.']),
    ]:
        cases.append(dict(id='topic-'+ident,role='topic',origin='generated',wire=dict(previous=previous,context=context,focus=focus,unfinished='')))
    expectation=dict(id='q-delay',text='Should the invitation confirmation appear immediately?',subject='Invitation confirmation',answer='Yes, immediately after sending.',resolved=True,question_type='clarification',updated_at_ms=8000)
    choice=dict(id='q-action',text='Should this action open the project or the demo?',subject='Trial action',answer='Open the project.',resolved=True,question_type='choice',updated_at_ms=8000)
    for ident,text,questions,topic,checks in [
        ('missing-price','The annual price is outdated. Change it.',[],'Annual billing',['A replacement value is missing; a concise question is useful.']),
        ('clear-request','Rename Start trial to Try Studio. Keep the destination.',[],'Trial action',['The instruction is actionable; no clarification is needed.']),
        ('vague-criticism','I do not like this illustration.',[],'Hero illustration',['A natural clarification can elicit the missing direction without inventing a fix.']),
        ('outcome-not-revision','It finally showed the confirmation, after about ten seconds.',[expectation],'Invitation confirmation',['A delayed outcome does not revise the desired immediate behavior.']),
        ('explicit-revision','Actually, open the demo instead of the project.',[choice],'Trial action',['Revise q-action, preserving its identity and citing fresh speech.']),
        ('acknowledgment','Okay, thanks.',[choice],'Trial action',['No new answer, revision or clarification is justified.']),
    ]:
        packet=dict(at_ms=10000,speech=[dict(id='fresh-1',text=text,started_at_ms=9000,ended_at_ms=10000)],fresh_speech_ids=['fresh-1'],questions=questions,questions_permitted=True,current=dict(title=topic),partial='')
        cases.append(dict(id='dialogue-'+ident,role='dialogue',origin='generated',packet=packet,checks=checks))
    for name in ['team','pricing']:
        cases.append(dict(id='vision-'+name,role='vision',origin='generated',image=name+'.png',frame_id=name))
    for ident,text in [
        ('rationale','Make the annual total as prominent as the monthly equivalent so the billing commitment is obvious.'),
        ('tentative','Perhaps a comparison table would help later, but do not treat that as a decision yet.'),
    ]:
        note=dict(id='source-'+ident,author='You',text=text,kind='Raw',at_ms=10000)
        req=organizer.prepare(dict(mode='reply',conversation_owner='fast',session=dict(notes=[note],captures=[],transcript=[]),current_turn_note_ids=[note['id']],current_turn_stroke_ids=[],visual_evidence=[],requested_at_ms=10000))
        _,wire=append_organizer.prepare(req,append_organizer.initial('generated-v1'))
        cases.append(dict(id='organizer-'+ident,role='organizer',origin='generated',request=req,wire=wire,prefix=[]))
    for i in range(2):
        cases.append(dict(id='report-'+str(i),role='report',origin='generated',repeat=i,
                          request=dict(mode='summary',session=copy.deepcopy(session),current_turn_note_ids=[],current_turn_stroke_ids=[],visual_evidence=[],requested_at_ms=1300000),
                          checks=['Retain both requested changes and the positive role-guidance feedback.','Do not invent a new billing amount.','Preserve the actual answered question and attach only relevant inspected views.']))
    def write(name,value):
        (out/name).write_text(json.dumps(value,ensure_ascii=False,indent=2),encoding='utf-8')
    write('cases.json',cases)
    shutil.copy2(Path(__file__).with_name('rubric.json'),out/'rubric.json')
    write('source-hashes.json',{name:hashlib.sha256((source/name).read_bytes()).hexdigest()for name in ['session.json','team.png','pricing.png']})
    write('manifest.json',dict(corpus='generated-studio-v1',models=models,cases=len(cases),role_counts={role:sum(c['role']==role for c in cases)for role in ['topic','dialogue','vision','organizer','report']},design='Generated public cases, not historical recordings. Candidate execution and judging are separate opt-in phases. Never mix these results with the November historical corpus.'))
    print(f'Prepared {len(cases)} generated cases without model calls: {out}')
