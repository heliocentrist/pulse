import json
import queue
from unittest.mock import patch
import pytest
import codex_transport
import openrouter_partner


def packet():
    return dict(mode='topic',session=dict(notes=[],captures=[]),_wire_context=dict(speech='Make the primary action clearer.'))


SCHEMA=dict(type='object',properties=dict(topic=dict(type='string')),required=['topic'],additionalProperties=False)


def test_codex_uses_same_schema_validation_without_openrouter_key_or_network():
    def generate(payload,timeout):
        assert payload['model']=='gpt-fixture'
        assert payload['response_format']['json_schema']['schema']==SCHEMA
        assert 'primary action' in json.dumps(payload)
        yield dict(choices=[dict(delta=dict(content='{"topic":"Primary action"}'))])
        yield dict(choices=[dict(delta={},finish_reason='stop')],usage=dict(cost=None,billing='chatgpt_subscription'))
    with patch.object(codex_transport.SERVER,'generate',generate),patch.object(openrouter_partner,'setting',side_effect=AssertionError('API key lookup not permitted')):
        value=openrouter_partner.run(packet(),[],'Return the topic',SCHEMA,config=dict(backend='codex',_codex_profile_override=dict(model='gpt-fixture',effort='low'),providers=[],zdr=True,model='legacy'),event=lambda _:None)
    assert value['topic']=='Primary action'
    assert value['provider']=='Codex / ChatGPT subscription'
    assert value['metrics']['usage']['cost'] is None


def test_codex_connection_failure_never_falls_back_to_openrouter():
    def fail(*args):raise ValueError('Subscription limit reached')
    with patch.object(codex_transport.SERVER,'generate',fail),patch.object(openrouter_partner,'setting',side_effect=AssertionError('No fallback')):
        with pytest.raises(ValueError,match='Subscription limit'):
            openrouter_partner.run(packet(),[],'Topic',SCHEMA,config=dict(backend='codex',_codex_profile_override=dict(model='gpt-fixture',effort='low'),providers=[],zdr=True,model='legacy'))


def test_codex_invalid_structured_output_is_rejected():
    def generate(*args):
        yield dict(choices=[dict(delta=dict(content='{"wrong":"field"}'))])
        yield dict(choices=[dict(delta={},finish_reason='stop')],usage={})
    with patch.object(codex_transport.SERVER,'generate',generate):
        with pytest.raises(ValueError,match='required schema'):
            openrouter_partner.run(packet(),[],'Topic',SCHEMA,config=dict(backend='codex',_codex_profile_override=dict(model='gpt-fixture',effort='low'),providers=[],zdr=True,model='legacy'))


def test_unexpected_tool_start_is_rejected():
    import time
    server=codex_transport.Server();server.messages=queue.Queue();server.deadline=time.monotonic()+1
    server.messages.put(dict(method='item/started',params=dict(item=dict(type='commandExecution'))))
    with pytest.raises(ValueError,match='Unexpected tool execution'):server.receive()


def test_turn_notifications_before_rpc_ack_are_preserved():
    import time
    server=codex_transport.Server();server.messages=queue.Queue();server.deadline=time.monotonic()+1
    server.send=lambda _:None
    delta=dict(method='item/agentMessage/delta',params=dict(delta='{"topic":'))
    server.messages.put(delta);server.messages.put(dict(id=1,result={'ok':True}))
    assert server.rpc('turn/start',{})=={'ok':True}
    assert server.receive()==delta


def test_codex_wire_schema_adaptation_preserves_the_local_contract():
    original=dict(type='object',properties=dict(frames=dict(type='array',uniqueItems=True,items=dict(type='string'))),required=['frames'],additionalProperties=False)
    wire=codex_transport.response_schema(original)
    assert 'uniqueItems'not in wire['properties']['frames']
    assert original['properties']['frames']['uniqueItems']is True
    from jsonschema import validate,ValidationError
    with pytest.raises(ValidationError):validate(dict(frames=['same','same']),original)


def test_effort_and_selected_role_model_reach_codex():
    def generate(payload,timeout):
        assert payload['model']=='evaluated-dialogue'
        assert payload['_codex_effort']=='medium'
        yield dict(choices=[dict(delta=dict(content='{"topic":"Test"}'))])
        yield dict(choices=[dict(delta={},finish_reason='stop')],usage={})
    with patch('codex_routing.resolve',return_value=dict(model='evaluated-dialogue',effort='medium')),patch.object(codex_transport.SERVER,'generate',generate):
        value=openrouter_partner.run(packet(),[],'Topic',SCHEMA,config=dict(backend='codex',codex_model='unmeasured',providers=[],zdr=True,model='legacy'),event=lambda _:None)
    assert value['model']=='evaluated-dialogue'


def test_duplicate_report_attachments_still_fail_at_app_boundary():
    schema=dict(type='object',properties=dict(frames=dict(type='array',uniqueItems=True,items=dict(type='string'))),required=['frames'],additionalProperties=False)
    def generate(*args):
        yield dict(choices=[dict(delta=dict(content='{"frames":["same","same"]}'))])
        yield dict(choices=[dict(delta={},finish_reason='stop')],usage={})
    with patch.object(codex_transport.SERVER,'generate',generate):
        with pytest.raises(ValueError,match='required schema'):
            openrouter_partner.run(packet(),[],'Frames',schema,config=dict(backend='codex',_codex_profile_override=dict(model='fixture',effort='low'),model='fixture',providers=[],zdr=True))
