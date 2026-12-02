"""One review turn via OpenRouter, with streaming preview and a validated final result."""
import json
import sys
from pathlib import Path
from openrouter_partner import run as run_remote
from review_config import options, emit
from partner_instructions import INSTRUCTIONS
import organizer

SCHEMA = {
    "type": "object", "additionalProperties": False,
    "properties": {
        "intervention": {"type":"string", "enum":["none","note","answer","question","decision"]},
        "message": {"type": "string", "maxLength":450},
        "summary": {"type": "string"},
        "question_answered": {"type": "boolean"},
        "recap": {"type":"string"},
        "observations": {"type": "array", "items": {
            "type": "object", "additionalProperties": False,
            "properties": {
                "item_id": {"type":["string","null"]},
                "source_note_ids": {"type":"array","items":{"type":"string"}},
                "frame_ids": {"type":"array","items":{"type":"string"}},
                "text": {"type": "string"},
                "kind": {"type": "string", "enum": ["Change", "Question", "Idea", "Decision", "Observation"]},
                "frame_id": {"type": ["string", "null"]},
                "point": {"anyOf": [{"type": "array", "items": {"type": "number"}, "minItems": 2, "maxItems": 2}, {"type": "null"}]},
            }, "required": ["item_id", "source_note_ids", "frame_ids", "text", "kind", "frame_id", "point"],
        }},
        "question_answers": {"type":"array","items":{"type":"object","additionalProperties":False,
            "properties":{"question_id":{"type":"string"},"source_note_ids":{"type":"array","items":{"type":"string"}},
                "answer":{"type":"string"},"resolved":{"type":"boolean"}},
            "required":["question_id","source_note_ids","answer","resolved"]}},
    }, "required": ["message", "intervention", "summary", "observations", "question_answered", "recap", "question_answers"],
}
SCHEMA['properties'] = {'visual_requests': {'type':'array','maxItems':2,
    'items':{'type':'string'}}, **SCHEMA['properties']}
SCHEMA['required'].append('visual_requests')
SCHEMA['properties'] = {key:SCHEMA['properties'][key] for key in
    ('visual_requests','question_answers','intervention','message','summary','question_answered','recap','observations')}
ORGANIZER_SCHEMA = organizer.schema(SCHEMA)


def run(request_path: Path, config=None, event=emit):
    request = json.loads(request_path.read_text(encoding="utf-8"))
    folder = request_path.parent.resolve()
    captures = request["session"].get("captures", [])
    selected = request.get("selected_frame")
    visuals = request.get("visual_evidence")
    if visuals is not None:
        if not isinstance(visuals, list) or len(visuals) > 3:
            raise ValueError("Invalid visual evidence")
        known = {c["id"]: c for c in captures}
        if any(v.get("frame_id") not in known for v in visuals):
            raise ValueError("Unknown annotated frame")
        ordered = [known[v["frame_id"]] for v in visuals]
    else:
        ordered = sorted(captures, key=lambda c: c["id"] == selected)[-3:]
        visuals = [{"frame_id": c["id"], "image": c["image"], "annotated": False} for c in ordered]
        request["visual_evidence"] = visuals
    images = []
    for visual in visuals:
        path = (folder / visual["image"]).resolve()
        if path.parent != folder or path.suffix != ".png":
            raise ValueError("Image is outside this review session")
        images.append(path)
    request["known_frame_ids"] = [c["id"] for c in captures]
    config = dict(options() if config is None else config)
    # The grounded organizer owns these calls in both the legacy visual and semantic
    # pipelines. Previously only cleanup/selective runs honored its configured model.
    if config.get('organizer_model') and not config.get('single_model_pipeline'):
        config = dict(config, model=config['organizer_model'],
                      providers=config.get('organizer_providers', config['providers']),
                      reasoning={'effort':'low'})
    if config.get('single_model_pipeline') or config.get('scene_pipeline') or config.get('selective_visuals'):config['semantic_pipeline']=True
    if config.get('selective_visuals') and (config.get('single_model_pipeline') or config.get('scene_pipeline')):
        raise ValueError('Selective visuals requires the unchanged semantic batching pipeline')
    if config.get('selective_visuals'):
        config=dict(config,model=config.get('organizer_model',config['model']),
            providers=config.get('organizer_providers',config['providers']),reasoning={'effort':'low'})
    config.setdefault('audit_path',str(folder/'model-calls.jsonl'))
    config.setdefault('run_kind','live')
    if not config.get('topic_tracker',True):request.pop('conversation_owner',None)
    if request.get('mode') in {'summary', 'artifact', 'reconcile'}:
        from final_report import run as report
        return report(request, folder, ORGANIZER_SCHEMA, config, run_remote, event)
    request = organizer.prepare(request)
    live_collection=request.get('conversation_owner')=='fast' and request.get('mode')=='reply'
    import live_organizer
    collection_instructions=live_organizer.INSTRUCTIONS if live_collection else organizer.INSTRUCTIONS
    collection_schema=live_organizer.schema(ORGANIZER_SCHEMA) if live_collection else ORGANIZER_SCHEMA
    def organized_call(req,imgs,instructions,schema,**kwargs):
        if not live_collection and request.get('conversation_owner')=='fast' and req.get('mode')!='vision':
            instructions+='\nThe fast conversation lane owns the Question/answer ledger. Do not create or update Questions, emit question_answers, or change their linked Decisions. Those answers are already acknowledged. Use their current state to ground the brief; do not duplicate their settled choices as new Decisions. Return question_answers=[] and never intervention=question.'
        cfg=kwargs.get('config') or config
        kwargs['config']=dict(cfg,audit_path=config['audit_path'],run_kind=config['run_kind'],
                              stage=cfg.get('stage','observer' if req.get('mode')=='vision' else req.get('mode','reply')))
        if config.get('append_only_organizer', False) and req.get('mode') in {'reply','summary','artifact'}:
            import append_organizer
            value = append_organizer.call(req,imgs,ORGANIZER_SCHEMA,kwargs['config'],folder,run_remote,kwargs.get('event',event))
        else:
            value = run_remote(req,imgs,instructions,schema,**kwargs)
        if req.get('mode')=='vision': return value
        if request.get('conversation_owner')=='fast':
            protected={n['id'] for n in request['session']['notes'] if n.get('kind')=='Question'}
            protected.update(n.get('decision_item_id') for n in request['session']['notes'] if n.get('kind')=='Question')
            value['question_answers']=[]
            value['operations']=[o for o in value.get('operations',[]) if o.get('kind')!='Question' and (o.get('item_id') is None or o.get('item_id') not in protected)]
            if value.get('intervention')=='question':value.update(intervention='none',message='')
        if req.get('_wire_context'):
            import review_context
            value=review_context.bind_source_words(value,req)
        value.setdefault('summary','');value.setdefault('recap','');value.setdefault('question_answered',False)
        value.setdefault('operations',[]);value.setdefault('question_answers',[])
        value.setdefault('message','');value.setdefault('intervention','none')
        if req.get('mode') in {'summary','artifact'}: value['operations']=[]
        try:
            if live_collection:value=live_organizer.preserve_uncertain_updates(value,req)
            compiled=organizer.compile_result(value,req)
            if live_collection:
                compiled['live_collection']=True
                compiled['clarification_hints']=[]  # Only the completed-speech partner authors questions.

            return compiled
        except ValueError as error:
            import time
            request_path.with_name(f'{request_path.stem}.rejected-{time.time_ns()}.json').write_text(
                json.dumps(dict(reason=str(error),result=value),ensure_ascii=False,indent=2),encoding='utf-8')
            error.usage_metrics=value.get('metrics')
            raise
    if (config.get('visual_context_strategy','baseline')!='baseline' or
        any(config.get(k,False)for k in ('single_model_pipeline','semantic_pipeline','scene_pipeline','selective_visuals'))):
        raise ValueError('Experimental pipelines live in archive/experiments. Use its explicit runner; the feedback app uses the adopted pipeline.')
    if config.get('visual_pipeline',True):
        from visual_context import run as run_pipeline
        result = run_pipeline(request,folder,collection_instructions,collection_schema,config,event,call=organized_call)
        request_path.with_suffix('.routing.json').write_text(
            json.dumps(result['visual_routing'],ensure_ascii=False,indent=2),encoding='utf-8')
        return result
    request['allow_visual_requests'] = False
    request["session"]["captures"] = ordered
    return organized_call(request, images, collection_instructions, collection_schema,event=event)


if __name__ == "__main__":
    destination = Path(sys.argv[2])
    try:
        result = run(Path(sys.argv[1]))
    except Exception as error:
        result = {"error": str(error) if isinstance(error, ValueError) else "Partner response could not be validated; retry the turn."}
    destination.write_text(json.dumps(result, ensure_ascii=False, indent=2), encoding="utf-8")

