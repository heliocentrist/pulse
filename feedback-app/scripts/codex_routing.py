"""Product-owned Codex role profiles, selected by the saved role evaluation.

The ChatGPT account's default and old codex_model setting are deliberately unused.
The explicit private override exists for reproducible evaluations, not the UI.
"""
import json
from pathlib import Path

ROLES=('topic','dialogue','vision','organizer','report')
POLICY=Path(__file__).with_name('codex_role_policy.json')

def policy():
    value=json.loads(POLICY.read_text(encoding='utf-8'))
    if set(value['profiles'])!=set(ROLES):raise ValueError('Codex role policy is incomplete.')
    return value

def profile(role):
    p=policy()['profiles'][role]
    if not p.get('model')or p['model']=='codex-default':raise ValueError('Codex role policy needs an evaluated model.')
    if p.get('effort')not in {'low','medium','high'}:raise ValueError('Unsupported Codex reasoning effort.')
    return dict(p)

def configure(config):
    config=dict(config)
    config['codex_profile_version']=policy()['version']
    for key,role in [('model','organizer'),('organizer_model','organizer'),('visual_model','vision'),
                     ('topic_model','topic'),('dialogue_model','dialogue'),('report_model','report')]:
        config[key]=profile(role)['model']
    for key in ('providers','organizer_providers','visual_providers','topic_providers','dialogue_providers'):
        config[key]=['local-codex']
    return config

def resolve(request,config):
    override=config.get('_codex_profile_override')
    if override is not None:
        if not override.get('model')or not override.get('effort'):raise ValueError('Evaluation override needs model and effort.')
        return dict(override)
    mode=request.get('mode');stage=config.get('stage')
    if mode=='topic'or stage=='topic_label':role='topic'
    elif mode=='dialogue'or stage=='review_dialogue':role='dialogue'
    elif mode=='vision'or stage=='observer':role='vision'
    elif mode in {'summary','artifact','reconcile','final_report'}or stage=='final_report':role='report'
    elif mode in {'reply','review_prepare'}:role='organizer'
    elif mode=='review_attribution':role='report'
    else:raise ValueError('No evaluated Codex profile for this review operation.')
    return dict(profile(role),role=role)

def availability(models):
    indexed={m['id']:m for m in models};missing=[]
    for role in ROLES:
        p=profile(role);model=indexed.get(p['model'])
        efforts=[e['reasoningEffort']for e in (model or{}).get('supportedReasoningEfforts',[])]
        if not model or p['effort']not in efforts:missing.append(role+': '+p['model']+' / '+p['effort'])
    return missing
