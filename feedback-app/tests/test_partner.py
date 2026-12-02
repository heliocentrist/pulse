"""Offline protocol tests: no microphone, credentials, or external requests."""
import asyncio
import json
import sys
import threading
from types import SimpleNamespace

import httpx
import pytest

import agent
import openrouter_partner as partner
import speech_stream


def response(**overrides):
    return {"visual_requests": [], "question_answers": [], "intervention": "note", "message": "Keep this tentative.", "summary": "",
            "question_answered": False, "recap": "- Maybe simplify the default.",
            "observations": [], **overrides}


def request():
    return {"mode": "reply", "current_turn_note_ids": ["current"], "current_turn_stroke_ids": [],
            "session": {"captures": [], "notes": [
                {"id": "current", "at_ms": 5, "text": "Maybe simplify this"},
                {"id": "future", "at_ms": 6, "text": "An unrelated queued thought"}],
                "quick_summary": "- Existing preference", "transcript": []}}


def client_for(chunks, received=None):
    def handle(req):
        if received is not None:
            received.append(json.loads(req.content))
        return httpx.Response(200, text=": heartbeat\n\n" + "\n\n".join(
            "data: " + (c if isinstance(c, str) else json.dumps(c)) for c in chunks) + "\n\n")
    return httpx.Client(transport=httpx.MockTransport(handle))


@pytest.fixture(autouse=True)
def config(monkeypatch):
    monkeypatch.setattr(partner, "setting", lambda *args: "fixture-key")
    monkeypatch.setattr(partner, "options", lambda: {"model": "fixture/model", "providers": ["fixture"], "zdr": True})


def test_streaming_draft_precedes_validated_final_and_usage_is_recorded():
    text = json.dumps(response(message='A "smaller" button — maybe.', intervention='answer'))
    chunks = [{"choices": [{"delta": {"content": text[i:i+9]}}]} for i in range(0, len(text), 9)]
    chunks += [{"choices": [], "usage": {"prompt_tokens": 100, "completion_tokens": 30}}, "[DONE]"]
    events, received = [], []
    with client_for(chunks, received) as client:
        result = partner.run(request(), [], agent.INSTRUCTIONS, agent.SCHEMA, events.append, client)
    assert len(events) > 1
    assert events[-1]["text"] == result["message"]
    assert result["metrics"]["usage"]["prompt_tokens"] == 100
    assert received[0]["provider"]["zdr"]
    assert received[0]["provider"]["require_parameters"]
    evidence = json.loads(received[0]["messages"][1]["content"][0]["text"].split("\n", 1)[1])
    assert [n["id"] for n in evidence["session"]["notes"]] == ["current"]
    assert evidence["session"]["quick_summary"] == "- Existing preference"


@pytest.mark.parametrize("chunks", [
    [{"error": {"code": "provider_error"}}, "[DONE]"],
    [{"choices": [{"delta": {"content": json.dumps(response())}}]}],
    [{"choices": [{"delta": {}, "finish_reason": "length"}]}, "[DONE]"],
    [{"choices": [{"delta": {"content": json.dumps(response(observations=[{
        "text": "Move it", "kind": "Change", "frame_id": "unknown", "point": [0.2,0.3]}]))}}]}, "[DONE]"],
    [{"choices": [{"delta": {"content": '{"message":"incomplete"}'}}]}, "[DONE]"],
])
def test_stream_failures_and_invalid_evidence_never_commit_a_brief(chunks):
    with client_for(chunks) as client, pytest.raises(Exception):
        partner.run(request(), [], agent.INSTRUCTIONS, agent.SCHEMA, lambda _: None, client)


def test_sse_comments_multiline_and_partial_escapes():
    assert list(partner.sse([": ping", 'data: {"a":', "data: 1}", ""])) == ['{"a":\n1}']
    assert partner.partial_message('{"message":"A \\u2') == "A "
    assert partner.partial_message('{"message":"A \\u263a') == "A ☺"


def test_quiet_structured_feedback_does_not_stream_a_bubble():
    value=response(message="",intervention="none",observations=[{
        "item_id":None,"text":"Make the label clearer","kind":"Change","source_note_ids":["current"],
        "frame_id":None,"frame_ids":[],"point":None}])
    req=request();req["session"]["notes"][0]["author"]="You"
    chunks=[{"choices":[{"delta":{"content":json.dumps(value)}}]},"[DONE]"]
    events=[]
    with client_for(chunks) as client:
        result=partner.run(req,[],agent.INSTRUCTIONS,agent.SCHEMA,events.append,client)
    assert len(result["observations"])==1
    assert not events


def test_compact_memory_keeps_old_open_and_answered_questions():
    req=request()
    req["session"]["notes"] += [
        {"id":"open","at_ms":1,"author":"Agent","kind":"Question","text":"Which button?","resolved":False},
        {"id":"answered","at_ms":2,"author":"Agent","kind":"Question","text":"Which price?","resolved":True,"answer":"Twenty"}]
    req["session"]["notes"] += [{"id":f"history-{i}","at_ms":3,"author":"You","text":"background"} for i in range(25)]
    kept={n["id"]:n for n in partner.compact(req)["session"]["notes"]}
    assert "open" in kept and kept["answered"]["answer"]=="Twenty"


def test_spoken_revision_without_focus_updates_the_question_without_an_extra_bubble():
    req=request()
    req['session']['notes'][0].update(author='You',text='Actually orange for the poster instead.')
    req['session']['notes'].append(dict(id='question',author='Agent',kind='Question',at_ms=1,
        text='Blue or orange for the poster?',resolved=True,answer='Blue.'))
    value=response(intervention='answer',message='Got it, orange it is.',question_answers=[{
        'question_id':'question','source_note_ids':['current'],'answer':'Orange.','resolved':True}])
    text=json.dumps(value)
    chunks=[{'choices':[{'delta':{'content':text[i:i+9]}}]} for i in range(0,len(text),9)]+['[DONE]']
    events=[]
    with client_for(chunks) as client:
        result=partner.run(req,[],agent.INSTRUCTIONS,agent.SCHEMA,events.append,client)
    assert result['question_answers'][0]['answer']=='Orange.'
    assert result['intervention']=='none' and result['message']==''
    assert not events


def test_unrelated_direct_answers_can_still_preview_when_no_question_is_updated():
    buffer='{"question_answers":[],"intervention":"answer","message":"It looks blue.'
    assert partner.conversational_preview(buffer,True)=='It looks blue.'
    assert partner.conversational_preview('{"question_answers":[',True)==''


def test_reports_cannot_modify_the_brief_or_answer_questions():
    req=request();req['mode']='summary'
    value=response(summary='A complete report.',question_answers=[dict(question_id='not-current',
        source_note_ids=['old'],answer='An incidental answer',resolved=True)])
    chunks=[{'choices':[{'delta':{'content':json.dumps(value)}}]},'[DONE]']
    with client_for(chunks) as client:
        result=partner.run(req,[],agent.INSTRUCTIONS,agent.SCHEMA,lambda _:None,client)
    assert result['summary']=='A complete report.'
    assert result['observations']==[] and result['question_answers']==[]
    assert result['intervention']=='none'


@pytest.mark.parametrize('kind', ['none','question'])
def test_only_actual_clarifications_enter_the_question_ledger(kind):
    req=request();req['session']['notes'][0]['author']='You'
    item=dict(item_id=None,source_note_ids=['current'],frame_ids=[],frame_id=None,point=None,
              kind='Question',text='An ambiguous issue described in a long paragraph.')
    value=response(intervention=kind,message='Which button should stay?' if kind=='question' else '',observations=[item])
    chunks=[{'choices':[{'delta':{'content':json.dumps(value)}}]},'[DONE]']
    with client_for(chunks) as client:
        result=partner.run(req,[],agent.INSTRUCTIONS,agent.SCHEMA,lambda _:None,client)
    if kind=='none': assert result['observations']==[]
    else: assert result['observations'][0]['text']=='Which button should stay?'


def test_old_background_answers_are_ignored_without_losing_current_feedback():
    req=request();req['session']['notes'][0]['author']='You'
    req['session']['notes'] += [dict(id='old',at_ms=1,author='You',text='Keep blue.'),
        dict(id='q',at_ms=2,author='Agent',kind='Question',text='Blue or orange?',resolved=False)]
    def item(source,text):
        return dict(item_id=None,source_note_ids=[source],frame_ids=[],frame_id=None,point=None,kind='Change',text=text)
    value=response(intervention='answer',message='Blue it is.',observations=[item('current','Make the label clearer.'),item('old','Keep blue.')],
        question_answers=[dict(question_id='q',source_note_ids=['old'],answer='Blue.',resolved=True)])
    chunks=[{'choices':[{'delta':{'content':json.dumps(value)}}]},'[DONE]']
    with client_for(chunks) as client:
        result=partner.run(req,[],agent.INSTRUCTIONS,agent.SCHEMA,lambda _:None,client)
    assert result['question_answers']==[] and not result['question_answered']
    assert [o['text'] for o in result['observations']]==['Make the label clearer.']
    assert result['intervention']=='none' and not result['message']


def test_partial_speech_replaces_text_and_final_is_deduplicated_with_word_time():
    events = []
    turns = speech_stream.Turns(events.append)
    turns.base_ms = 1000
    turns.accept({"type": "SpeechStarted", "timestamp": 100})
    for text in ["Maybe", "Maybe simplify"]:
        turns.accept({"type": "Turn", "turn_order": 0, "transcript": text, "end_of_turn": False})
    final = {"type": "Turn", "turn_order": 0, "transcript": "Maybe simplify this.",
             "end_of_turn": True, "turn_is_formatted": True,
             "words": [{"text": "Maybe", "start": 100, "end": 400, "confidence": 0.9}]}
    turns.accept(final)
    turns.accept(final)
    assert [e["type"] for e in events] == ["speech_started", "partial", "partial", "speech"]
    assert events[-1]["started_at_ms"] == 1100
    assert events[-1]["words"][0]["ended_at_ms"] == 1400
    assert events[-1]["text"] == "Maybe simplify this."


@pytest.mark.parametrize('model', ['universal-3-6-pro', 'universal-streaming-english'])
def test_pause_sends_terminate_and_receives_last_final_without_a_real_microphone(monkeypatch, model):
    import websockets
    events, sent = [], []
    stop = threading.Event()

    class Socket:
        def __init__(self):
            self.messages = asyncio.Queue()
        async def recv(self):
            return json.dumps({"type": "Begin", "configuration": {"model": model}})
        async def send(self, data):
            sent.append(data)
            if isinstance(data, str) and json.loads(data)["type"] == "Terminate":
                await self.messages.put(json.dumps({"type": "Turn", "turn_order": 0,
                    "transcript": "Keep this idea.", "end_of_turn": True, "turn_is_formatted": True,
                    "words": [{"text":"Keep", "start":0,"end":80,"confidence":1.}]}))
                await self.messages.put(json.dumps({"type":"Termination", "audio_duration_seconds":1,
                    "session_duration_seconds":2}))
        def __aiter__(self):
            return self
        async def __anext__(self):
            return await self.messages.get()
    class Connection:
        async def __aenter__(self):
            return Socket()
        async def __aexit__(self, *_):
            pass
    class Microphone:
        def __init__(self, **kwargs):
            self.callback = kwargs["callback"]
        def __enter__(self):
            self.callback(b"\0\0"*1600,1600,None,False)
            asyncio.get_running_loop().call_later(0.03, stop.set)
        def __exit__(self, *_):
            pass
    monkeypatch.setattr(websockets, "connect", lambda *a, **k: Connection())
    monkeypatch.setitem(sys.modules, "sounddevice", SimpleNamespace(RawInputStream=Microphone))
    monkeypatch.setattr(speech_stream, "setting", lambda *args: "fixture-key")
    monkeypatch.setattr(speech_stream, "options", lambda: dict(speech_model=model,
        speech_mode='balanced', speech_host='streaming.assemblyai.com'))
    monkeypatch.setattr(speech_stream, "emit", events.append)
    # Turns' default callback is bound at definition time; replace it explicitly.
    original = speech_stream.Turns
    monkeypatch.setattr(speech_stream, "Turns", lambda: original(events.append))
    asyncio.run(speech_stream.stream(stop))
    assert any(isinstance(data,bytes) for data in sent)
    assert json.loads(sent[-1]) == {"type":"Terminate"}
    assert [e for e in events if e["type"]=="speech"][0]["text"] == "Keep this idea."
    assert [e for e in events if e["type"]=='speech_usage'][0]['session_duration_seconds']==2


def test_economy_model_requests_formatting_and_pro_keeps_its_latency_mode():
    assert speech_stream.connection_params(dict(speech_model='universal-streaming-english')) == dict(
        sample_rate=16000, speech_model='universal-streaming-english', format_turns='true')
    assert speech_stream.connection_params(dict(speech_model='universal-3-6-pro',speech_mode='balanced')) == dict(
        sample_rate=16000, speech_model='universal-3-6-pro',mode='balanced')


def test_unformatted_economy_final_waits_for_formatted_revision_without_losing_or_duplicating_words():
    events=[]
    turns=speech_stream.Turns(events.append)
    turns.base_ms=1000
    raw=dict(type='Turn',turn_order=1,transcript='keep blue',end_of_turn=True,turn_is_formatted=False,
             words=[dict(text='keep',start=100,end=300,confidence=.9),dict(text='blue',start=300,end=500,confidence=.9)])
    turns.accept(raw)
    assert not [e for e in events if e['type']=='speech']
    turns.accept(dict(raw,turn_is_formatted=True,transcript='Keep blue.'))
    turns.accept(dict(raw,turn_is_formatted=True,transcript='Keep blue.'))
    finals=[e for e in events if e['type']=='speech']
    assert len(finals)==1 and finals[0]['text']=='Keep blue.'
    assert finals[0]['words'][0]['started_at_ms']==1100


def test_call_audit_records_generation_usage_and_failure_without_content(tmp_path):
    path=tmp_path/'calls.jsonl'
    cfg=dict(model='fixture/model',providers=['fixture'],zdr=True,audit_path=str(path),stage='organizer',run_kind='test')
    chunks=[{'id':'gen-fixture','choices':[{'delta':{'content':json.dumps(response())}}]},
            {'choices':[],'usage':{'prompt_tokens':100,'completion_tokens':20,'cost':.001}},'[DONE]']
    with client_for(chunks) as client:
        partner.run(request(),[],agent.INSTRUCTIONS,agent.SCHEMA,lambda _:None,client,cfg)
    with client_for([{'error':{'code':'fixture'}}]) as client,pytest.raises(ValueError):
        partner.run(request(),[],agent.INSTRUCTIONS,agent.SCHEMA,lambda _:None,client,cfg)
    rows=[json.loads(line) for line in path.read_text().splitlines()]
    assert rows[0]['generation_id']=='gen-fixture' and rows[0]['usage']['cost']==.001
    assert rows[0]['status']=='completed' and rows[1]['status']=='failed'
    assert rows[0]['attempt_id']!=rows[1]['attempt_id']
    assert all('Maybe simplify this' not in json.dumps(row) and 'fixture-key' not in json.dumps(row) for row in rows)
