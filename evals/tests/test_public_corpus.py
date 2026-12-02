"""The public corpus builds offline and preserves source/evaluation boundaries."""
import importlib.util
import json
import sys
from pathlib import Path

ROOT=Path(__file__).resolve().parents[2]
sys.path.insert(0,str(ROOT/'feedback-app/scripts'))
sys.path.insert(0,str(ROOT/'evals'))


def test_generated_corpus_is_offline_complete_and_source_is_unchanged(tmp_path,monkeypatch):
    import openrouter_partner
    from synthetic import generate
    monkeypatch.setattr(openrouter_partner,'run',lambda *a,**k:(_ for _ in ()).throw(AssertionError('No model calls during generation')))
    source=ROOT/'examples/review-demo/session.json'
    before=source.read_bytes()
    out=tmp_path/'evaluation'
    generate(out,['model-under-test'])
    cases=json.loads((out/'cases.json').read_text(encoding='utf-8'))
    manifest=json.loads((out/'manifest.json').read_text(encoding='utf-8'))
    assert len(cases)==15 and len({c['id']for c in cases})==15
    assert manifest['role_counts']==dict(topic=3,dialogue=6,vision=2,organizer=2,report=2)
    assert all(c['origin']=='generated'for c in cases)
    for case in cases:
        if case['role']=='vision':assert(out/'frozen'/case['image']).is_file()
        if case['role']=='dialogue':assert not case['packet']['partial']
    assert source.read_bytes()==before


def test_summary_keeps_failed_attempt_latency_and_does_not_invent_quality(tmp_path,monkeypatch):
    import role_eval
    monkeypatch.setattr(role_eval,'MODELS',['candidate'])
    role_eval.write(tmp_path/'cases.json',[dict(id='topic-one',role='topic'),dict(id='topic-two',role='topic')])
    for ident,status,wall in [('topic-one','completed',100),('topic-two','failed',9000)]:
        role_eval.write(tmp_path/'candidates/candidate'/ident/'result.json',dict(case_id=ident,status=status,wall_ms=wall,metrics=dict(prompt_tokens=10)))
    role_eval.summarize(tmp_path)
    row=next(r for r in role_eval.read(tmp_path/'summary.json')if r['model']=='candidate'and r['role']=='topic')
    assert row['completed']==1 and row['n']==2
    assert row['latency_p95_ms']==100 and row['latency_p95_all_attempts_ms']==9000
    assert row['mean_score']is None and row['cost_usd']is None


def test_custom_judge_is_forwarded_to_workers_and_used_for_summary(tmp_path,monkeypatch):
    import role_eval
    commands=[]
    class Process:
        returncode=0
        def poll(self):return 0
    monkeypatch.setattr(role_eval.subprocess,'Popen',lambda cmd,**kwargs:(commands.append(cmd)or Process()))
    role_eval.launch(tmp_path,'judge-worker',['0'],extra=['--judge-model','review-judge'])
    assert commands[0][-2:]==['--judge-model','review-judge']
    monkeypatch.setattr(role_eval,'MODELS',['candidate'])
    role_eval.write(tmp_path/'manifest.json',dict(primary_judge_model='review-judge'))
    role_eval.write(tmp_path/'cases.json',[dict(id='case',role='topic')])
    role_eval.write(tmp_path/'candidates/candidate/case/result.json',dict(case_id='case',status='completed',wall_ms=100,metrics={}))
    role_eval.write(tmp_path/'judgments-review-judge/case/result.json',dict(assessments=[dict(model='candidate',scores=dict(grounding=3),hard_failures=[])]))
    role_eval.summarize(tmp_path)
    row=next(r for r in role_eval.read(tmp_path/'summary.json')if r['model']=='candidate'and r['role']=='topic')
    assert row['scored']==1 and row['mean_score']==3
