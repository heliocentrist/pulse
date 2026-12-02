"""Single-purpose provisional topic label. No question or answer contract."""
import json
import ssl
import sys
import time

import httpx
import truststore
from openrouter_partner import run as remote
from review_config import options, emit

INSTRUCTIONS = ('Name the current product/design concern in 2-6 ordinary words. '
                'Latest clear speech, including unfinished speech, overrides older context and previous. '
                'Use context to resolve references and transcription slips. Keep a stable concern label '
                'rather than narrating each action; switch for a clear new subject. Do not infer a problem '
                'is solved from vague acknowledgments. Never invent visual facts or echo fragments. '
                'If current focus is unclear, return "" rather than revive an old concern.')
SCHEMA = {'type':'object', 'properties':{'topic':{'type':'string'}},
          'required':['topic'], 'additionalProperties':False}


def context(packet):
    previous = (packet.get('current') or {}).get('title', '')[:70]
    end=packet.get('at_ms',0)
    recent=[n for n in packet.get('speech',[]) if 0<=end-n.get('ended_at_ms',0)<=35000][-10:]
    selected=[];remaining=3200
    for n in reversed(recent):
        text=n.get('text','')
        if len(text)>remaining:break
        selected.append(n);remaining-=len(text)
    selected.reverse()
    cutoff=end-12000  # Wall time: an old final must not remain "focus" indefinitely.
    return dict(previous=previous,
                context=[n['text'] for n in selected if n.get('ended_at_ms',0)<cutoff],
                focus=[n['text'] for n in selected if n.get('ended_at_ms',0)>=cutoff],
                unfinished=str(packet.get('partial',''))[-700:])



def run(packet, client=None, call=remote, config=None):
    cfg = dict(options() if config is None else config)
    if not cfg.get('topic_tracker', True): return {'disabled':True}
    cfg.update(model=cfg.get('topic_model',cfg['visual_model']),
               providers=cfg.get('topic_providers',cfg['visual_providers']),
               reasoning={'effort':'low'},max_tokens=40,read_timeout=8,
               deadline_seconds=9,stage='topic_label',schema_name='pulse_topic',
               run_kind='split_conversation')
    if packet.get('audit_path'):cfg['audit_path']=packet['audit_path']
    wire=context(packet)
    value=call(dict(mode='topic',session=dict(notes=[],captures=[]),_wire_context=wire),
               [],INSTRUCTIONS,SCHEMA,config=cfg,client=client,event=lambda _:None)
    label=value['topic'].strip()
    if len(label)>70:raise ValueError('Topic label too long')
    # Native compatibility fields are generated LOCALLY, not requested from the model.
    value.update(title=label,detail='',confidence=1.,question='',question_answers=[],
                 transition='clear' if not label else 'keep' if label==wire['previous'] else 'switch')
    return value


def serve():
    with httpx.Client(timeout=httpx.Timeout(8,connect=5),follow_redirects=False,
                      verify=truststore.SSLContext(ssl.PROTOCOL_TLS_CLIENT)) as client:
        for line in sys.stdin:
            start=time.monotonic()
            try:
                value=run(json.loads(line),client=client)
                emit(dict(type='topic_result',value=value,worker_ms=round((time.monotonic()-start)*1000)))
            except Exception:
                emit(dict(type='topic_result',error='Topic connection unavailable',
                          worker_ms=round((time.monotonic()-start)*1000)))


if __name__=='__main__':serve()
