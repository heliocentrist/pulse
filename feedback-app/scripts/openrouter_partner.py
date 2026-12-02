"""Bounded multimodal review turns over OpenRouter SSE, without agent tools."""
import copy
import json
import re
import ssl
import time

import httpx
import truststore
from jsonschema import validate, ValidationError

from review_config import emit, options, setting


def compact(request):
    request = copy.deepcopy(request)
    session = request["session"]
    if session.get("review_plan"):
        from optional_review import live_hint
        request["review_scope"]=live_hint(session)
    session.pop("review_plan",None)
    session.pop("review_context_events",None)
    session.pop("review_navigation_events",None)
    if request.get("mode") != "reply":
        if 'organizer_context' in request:
            session['notes']=[n for n in session.get('notes',[]) if n.get('author')!='Agent']
        return request
    current = set(request.get("current_turn_note_ids") or [])
    focused = (request.get("interaction_context") or {}).get("note_id")
    notes = session.get("notes", [])
    for n in notes:
        if n.get('author')=='You':
            for key in ('kind','resolved','intent_confirmed','answer','answer_note_ids','decision_item_id','history','evidence'):
                n.pop(key,None)
        n.pop('history',None)
    current_times = [n["at_ms"] for n in notes if n["id"] in current]
    cutoff = max(current_times, default=2**63)
    history = [n for n in notes if n["at_ms"] <= cutoff and n["id"] not in current][-16:]
    ids = current | {n["id"] for n in history} | {focused} | {n["id"] for n in notes if n.get("author")=="Agent"}
    session["notes"] = [n for n in notes if n["id"] in ids]
    session["transcript"] = [t for t in session.get("transcript", []) if t.get("note_id") in current]
    strokes = set(request.get("current_turn_stroke_ids") or [])
    session["strokes"] = [s for s in session.get("strokes", []) if s.get("id") in strokes]
    session["agent_updates"] = session.get("agent_updates", [])[-3:]
    session["interactions"] = session.get("interactions", [])[-12:]
    session["visual_moments"] = []  # visual_timeline already contains the relevant associations.
    session["artifacts"] = []
    session["summary"] = ""
    if 'organizer_context' in request:
        session['notes']=[n for n in session['notes'] if n.get('author')!='Agent']
    return request


def partial_message(buffer):
    match = re.search(r'"message"\s*:\s*"', buffer)
    if not match:
        return ""
    start = i = match.end()
    while i < len(buffer):
        if buffer[i] == '"':
            break
        if buffer[i] == "\\":
            length = 6 if buffer[i + 1:i + 2] == "u" else 2
            if i + length > len(buffer):
                break
            i += length
        else:
            i += 1
    try:
        return json.loads('"' + buffer[start:i] + '"').encode("utf-8", "ignore").decode("utf-8")
    except ValueError:
        return ""


def conversational_preview(buffer, has_questions, has_visual_requests=False, has_item_requests=False):
    if has_item_requests:
        match = re.search(r'"item_requests"\s*:\s*',buffer)
        if not match:return ''
        try: needed,_ = json.JSONDecoder().raw_decode(buffer[match.end():])
        except ValueError:return ''
        if not isinstance(needed,list) or needed:return ''
    if has_visual_requests:
        match = re.search(r'"visual_requests"\s*:\s*', buffer)
        if not match:
            return ""
        try:
            needed, _ = json.JSONDecoder().raw_decode(buffer[match.end():])
        except ValueError:
            return ""
        if not isinstance(needed, list) or needed:
            return ""
    if has_questions:
        # Wait for question links so an answer never flashes an extra bubble.
        match = re.search(r'"question_answers"\s*:\s*', buffer)
        if not match:
            return ""
        try:
            answers, _ = json.JSONDecoder().raw_decode(buffer[match.end():])
        except ValueError:
            return ""
        if not isinstance(answers, list) or answers:
            return ""
    mode = re.search(r'"intervention"\s*:\s*"(decision|question|answer)"', buffer)
    return partial_message(buffer) if mode else ""


def sse(lines):
    """Handle comments, multiline data fields and an EOF without a trailing blank."""
    data = []
    for line in lines:
        if not line:
            if data:
                yield "\n".join(data)
                data.clear()
        elif line.startswith("data:"):
            data.append(line[5:].lstrip(" "))
    if data:
        yield "\n".join(data)


def body(request, images, instructions, schema, config, image_stats=None):
    evidence = request.get('_wire_context')
    content = [{"type": "text", "text": "Review evidence:\n" + json.dumps(
        evidence if evidence is not None else compact(request), ensure_ascii=False,
        separators=(',',':') if evidence is not None else None)}]
    import base64
    import model_images
    originals=set(request.get('_original_image_names',[]))
    image_blocks=[];delivery=[]
    for index,image in enumerate(images):
        labels=request.get('_image_labels') or []
        if index < len(labels):
            image_blocks.append({'type':'text','text':f'Saved screenshot {labels[index]} (image_index {index}):'})
        encoded,stats=model_images.encode(image,config,original=image.name in originals)
        if image_stats is not None:image_stats.append(stats)
        delivery.append(dict(index=index,**{k:stats[k] for k in ('original_size','sent_size','resized')}))
        image_blocks.append({"type": "image_url", "image_url": {
            "url": "data:image/png;base64," + base64.b64encode(encoded).decode("ascii")}})
    if delivery:content.append({"type":"text","text":"Attachment delivery (same aspect ratio and normalized coordinates): "+json.dumps(delivery,separators=(',',':'))})
    content.extend(image_blocks)
    if '_append_capture' in request:
        # Save immutable blocks without transport-only cache markers.
        import copy
        request['_append_capture']['content'] = copy.deepcopy(content)
    messages = list(request.get('_prefix_messages', [])) + [{"role":"user", "content":content}]
    if config.get('append_only') and config['model'].startswith('anthropic/'):
        # Cache through the newest input, not just the small system prompt. The prior
        # boundary stays within lookback because each turn appends only two messages.
        content[-1]['cache_control'] = {'type':'ephemeral'}
    system = instructions
    if config.get('cache_instructions') and config['model'].startswith('anthropic/'):
        system = [{'type':'text','text':instructions,'cache_control':{'type':'ephemeral'}}]
    payload = {"model": config["model"], "stream": True, "max_tokens": config.get("max_tokens", 6000),
            "reasoning": config.get("reasoning", {"enabled": False}),
            "provider": {"only": config["providers"], "sort": "latency",
                         "require_parameters": True, "data_collection": "deny", "zdr": config["zdr"]},
            "messages": [{"role": "system", "content": system}] + messages,
            "response_format": {"type": "json_schema", "json_schema": {
                "name": config.get("schema_name", "pulse_partner_turn"), "strict": True, "schema": schema}}}
    if config.get('session_id'): payload['session_id'] = config['session_id']
    return payload


def run(request, images, instructions, schema, event=emit, client=None, config=None):
    config = config or options()
    codex = config.get('backend') == 'codex'
    if codex:
        from codex_transport import Client
        from codex_routing import resolve
        selected=resolve(request,config)
        config = dict(config,model=selected['model'],codex_effort=selected['effort'])
        client = Client(timeout=config.get('codex_timeout_seconds',max(20,config.get('deadline_seconds',40))))
        key = 'local-codex-transport'
    else:
        key = setting("OPENROUTER_API_KEY")
        if not key:
            raise ValueError("Configure OPENROUTER_API_KEY locally to connect the partner.")
    prepared_at=time.monotonic();image_stats=[]
    payload = body(request, images, instructions, schema, config,image_stats)
    if codex: payload['_codex_effort']=config.get('codex_effort','low')
    image_preparation_ms=round((time.monotonic()-prepared_at)*1000)
    started = time.monotonic()
    buffer = ""
    first_ms = None
    preview_ms = None
    preview = ""
    usage = {}
    generation_id = None
    failure = None
    has_questions = any(n.get("author") == "Agent" and n.get("kind") == "Question"
                        for n in request["session"].get("notes", []))
    finished = False
    own_client = client is None
    client = client or httpx.Client(timeout=httpx.Timeout(config.get("read_timeout",25.), connect=10.), follow_redirects=False,
                                    verify=truststore.SSLContext(ssl.PROTOCOL_TLS_CLIENT))
    try:
        with client.stream("POST", "https://openrouter.ai/api/v1/chat/completions",
                           headers={"Authorization": f"Bearer {key}", "X-OpenRouter-Title": "Pulse Review"},
                           json=payload) as response:
            if response.status_code != 200:
                response.read()
                try:
                    detail=response.json().get('error',{})
                    message=detail.get('message','')
                    raw=(detail.get('metadata') or {}).get('raw')
                    if isinstance(raw,str):
                        try:message+=' '+str(json.loads(raw).get('error',{}).get('message',''))
                        except ValueError:pass
                    message=re.sub(r'sk-[A-Za-z0-9_-]+','[redacted]',str(message))[:800]
                except (ValueError,AttributeError):message=''
                raise ValueError(f"OpenRouter returned HTTP {response.status_code}. {message}")
            for data in sse(response.iter_lines()):
                if time.monotonic() - started > config.get('_eval_deadline_seconds',config.get("deadline_seconds",95)):
                    raise ValueError("Partner response timed out; your local notes are saved.")
                if data == "[DONE]":
                    finished = True
                    break
                chunk = json.loads(data)
                generation_id = chunk.get('id') or generation_id
                if "error" in chunk:
                    raise ValueError("OpenRouter could not finish the response; your local notes are saved.")
                usage = chunk.get("usage") or usage
                for choice in chunk.get("choices", []):
                    if choice.get("finish_reason") in {"length", "content_filter", "error"}:
                        raise ValueError("Partner response was incomplete; retry this turn.")
                    text = choice.get("delta", {}).get("content") or ""
                    if text:
                        if first_ms is None:
                            first_ms = round((time.monotonic() - started) * 1000)
                        buffer += text
                        if len(buffer) > 256_000:
                            raise ValueError("Partner response exceeded the review limit")
                        next_preview = conversational_preview(buffer, has_questions, "visual_requests" in schema.get("properties",{}), "item_requests" in schema.get('properties',{}))
                        if next_preview and next_preview != preview:
                            preview = next_preview
                            if preview_ms is None:preview_ms=round((time.monotonic()-started)*1000)
                            event({"type": "reply_preview", "text": preview})
            if not finished:
                raise ValueError("Partner connection ended before completion; retry this turn.")
        value = json.loads(buffer)
        try:
            validate(value, schema)
        except ValidationError:
            error = ValueError('Partner returned a response outside its required schema')
            error.usage_metrics = {"first_token_ms":first_ms,"total_ms":round((time.monotonic()-started)*1000),"usage":usage}
            raise error
        if request.get('mode') in {'summary','artifact'}:
            # Reports are read-only even if a model returns an incidental patch.
            value['observations'] = []
            value['question_answers'] = []
            value['question_answered'] = False
            value['intervention'] = 'none'
            value['message'] = ''
        known = set(request.get("known_frame_ids",[c["id"] for c in request["session"].get("captures", [])]))
        notes={n["id"]:n for n in request["session"].get("notes",[])}
        current=set(request.get("current_turn_note_ids") or [])
        if 'observations' in value:
            # The question ledger contains questions actually asked, not every ambiguity.
            value['observations'] = [o for o in value['observations'] if not (
                o['kind']=='Question' and o['item_id'] is None and value.get('intervention')!='question')]
            for item in value['observations']:
                existing = notes.get(item['item_id'])
                if existing and existing.get('kind')=='Question':
                    item['text'] = existing['text']
                    item['kind'] = 'Question'
                elif item['kind']=='Question' and value.get('message','').strip():
                    item['text'] = value['message'].strip()
        for item in value.get("observations", []):
            if item["frame_id"] is not None and item["frame_id"] not in known:
                raise ValueError("Partner referred to an unknown screenshot")
            if item["point"] is not None and (item["frame_id"] is None or
                    not all(isinstance(n, (int, float)) and 0 <= n <= 1 for n in item["point"])):
                raise ValueError("Partner returned an invalid screen reference")
        for item in value.get("observations", []):
            if item["item_id"] is not None and (item["item_id"] not in notes or notes[item["item_id"]].get("author")!="Agent"):
                raise ValueError("Partner tried to update an unknown brief item")
            if any(i not in notes or notes[i].get("author")!="You" for i in item["source_note_ids"]):
                raise ValueError("Partner returned unknown source notes")
            if any(f not in known for f in item["frame_ids"]):
                raise ValueError("Partner returned an unknown related screenshot")
        had_question_answers = bool(value.get('question_answers'))
        supported_answers = []
        for answer in value.get("question_answers", []):
            q=notes.get(answer["question_id"])
            if not q or q.get("author")!="Agent" or q.get("kind")!="Question":
                raise ValueError("Partner answered an unknown question")
            if any(i not in notes or notes[i].get("author")!="You" for i in answer["source_note_ids"]):
                raise ValueError("Question answer used an unknown user statement")
            if answer['source_note_ids'] and all(i in current for i in answer['source_note_ids']):
                supported_answers.append(answer)
        if 'question_answers' in value:
            value['question_answers'] = supported_answers
            if not supported_answers: value['question_answered'] = False
        if request.get('mode')=='reply' and not request.get('repair_history'):
            # Repeating an old answer or edit from background is not a new user turn.
            value['observations'] = [o for o in value.get('observations',[])
                                     if current.intersection(o['source_note_ids'])]
        if any(i not in known for i in value.get("visual_requests", [])):
            raise ValueError("Partner requested an unknown screenshot")
        if had_question_answers and value.get("intervention") in {"answer", "decision"}:
            # Acknowledgment belongs to the original question, not a second bubble.
            value["intervention"] = "none"
            value["message"] = ""
        value["provider"] = "Codex / ChatGPT subscription" if codex else "OpenRouter"
        value["model"] = usage.get('model',config['model']) if codex else config["model"]
        value["metrics"] = {"generation_id": generation_id, "first_token_ms": first_ms, "first_preview_ms":preview_ms,"image_preparation_ms":image_preparation_ms,"images":image_stats, "total_ms": round((time.monotonic() - started) * 1000), "usage": usage}
        return value
    except httpx.HTTPError as error:
        failure = error
        raise ValueError("Partner connection failed or timed out. Check the network and retry.") from error
    except Exception as error:
        failure = error
        if usage and not getattr(error,'usage_metrics',None):
            error.usage_metrics = dict(generation_id=generation_id,first_token_ms=first_ms,first_preview_ms=preview_ms,image_preparation_ms=image_preparation_ms,images=image_stats,total_ms=round((time.monotonic()-started)*1000),usage=usage)
        raise
    finally:
        import call_audit
        call_audit.record(config,payload,dict(generation_id=generation_id,first_token_ms=first_ms,first_preview_ms=preview_ms,image_preparation_ms=image_preparation_ms,images=image_stats,
            total_ms=round((time.monotonic()-started)*1000),usage=usage),failure)
        if own_client:
            client.close()
