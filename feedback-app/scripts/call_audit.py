"""Per-attempt metadata only: no prompts, images, transcript text or credentials."""
import hashlib
import json
import threading
import time
import uuid
from pathlib import Path

LOCK=threading.Lock()
def record(config,payload,metrics,error=None):
    path=config.get('audit_path')
    if not path:return
    system=payload['messages'][0]['content']
    if isinstance(system,list):system=''.join(p.get('text','') for p in system)
    messages=payload['messages'][1:]
    blocks=[b for m in messages for b in (m['content'] if isinstance(m['content'],list) else [{'type':'text','text':m['content']}])]
    last=messages[-1]['content']
    prefix=json.dumps(payload['messages'][:-1],ensure_ascii=False,sort_keys=True,separators=(',',':'))
    row=dict(attempt_id=uuid.uuid4().hex,at_unix_ms=round(time.time()*1000),
        run_kind=config.get('run_kind','live'),stage=config.get('stage','reviewer'),model=config['model'],
        prompt_version=hashlib.sha256(system.encode()).hexdigest()[:16],
        image_count=sum(b.get('type')=='image_url' for b in blocks),
        system_chars=len(system),evidence_chars=sum(len(b.get('text','')) for b in blocks),
        schema_chars=len(json.dumps(payload['response_format']['json_schema']['schema'],ensure_ascii=False)),
        append_only=bool(config.get('append_only')),message_count=len(payload['messages']),
        prefix_sha256=hashlib.sha256(prefix.encode()).hexdigest(),
        prefix_chars=len(prefix),new_evidence_chars=sum(len(b.get('text','')) for b in last),
        new_image_count=sum(b.get('type')=='image_url' for b in last),
        session_id=config.get('session_id'),
        status='failed' if error else 'completed' ,error_type=type(error).__name__ if error else None,**metrics)
    try:
        with LOCK:
            target=Path(path);target.parent.mkdir(parents=True,exist_ok=True)
            with target.open('a',encoding='utf-8') as f:f.write(json.dumps(row,ensure_ascii=False)+'\n')
    except OSError:
        # Telemetry failures must not discard feedback or trigger another inference.
        pass
