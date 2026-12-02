from unittest.mock import patch
import pytest
import codex_routing

@pytest.fixture
def evaluated():
    profiles={r:dict(model='evaluated-'+r,effort='medium'if r in {'organizer','report'}else'low')for r in codex_routing.ROLES}
    with patch.object(codex_routing,'policy',return_value=dict(version='fixture-1',profiles=profiles)):
        yield profiles

def test_default_and_legacy_model_cannot_override_product_routing(evaluated):
    cfg=codex_routing.configure(dict(codex_model='codex-default',model='legacy',backend='codex'))
    assert cfg['topic_model']=='evaluated-topic'
    assert cfg['organizer_model']=='evaluated-organizer'
    assert cfg['report_model']=='evaluated-report'
    assert codex_routing.resolve(dict(mode='final_report'),cfg)==dict(evaluated['report'],role='report')

@pytest.mark.parametrize('mode,stage,role',[('topic','topic_label','topic'),('dialogue','review_dialogue','dialogue'),
    ('vision','observer','vision'),('reply','reply','organizer'),('summary','reply','report'),('artifact','reply','report')])
def test_role_is_selected_at_transport_boundary(evaluated,mode,stage,role):
    assert codex_routing.resolve(dict(mode=mode),dict(stage=stage))==dict(evaluated[role],role=role)

def test_unavailable_profile_is_reported_without_choosing_account_default(evaluated):
    models=[dict(id=p['model'],supportedReasoningEfforts=[dict(reasoningEffort=p['effort'])])for p in evaluated.values()]
    assert codex_routing.availability(models)==[]
    models=[m for m in models if m['id']!='evaluated-vision']
    models.append(dict(id='account-default',isDefault=True,supportedReasoningEfforts=[dict(reasoningEffort='low')]))
    assert codex_routing.availability(models)==['vision: evaluated-vision / low']

def test_eval_override_is_explicit_and_not_taken_from_legacy_model(evaluated):
    assert codex_routing.resolve(dict(mode='reply'),dict(codex_model='unmeasured'))['model']=='evaluated-organizer'
    override=dict(model='eval-candidate',effort='medium')
    assert codex_routing.resolve(dict(mode='rubric'),dict(_codex_profile_override=override))==override

def test_unknown_operation_does_not_silently_use_default(evaluated):
    with pytest.raises(ValueError,match='No evaluated'):
        codex_routing.resolve(dict(mode='unknown'),{})
