"""Explicit opt-in live check; only generated text, UI metadata and image are sent."""
import json
import struct
import time
import zlib
from pathlib import Path

from agent import run
from review_config import ROOT


def png(path):
    w,h=400,240
    pixels=bytearray()
    for y in range(h):
        pixels.append(0)
        for x in range(w):
            pixels.extend((80,120,100) if 50<x<180 and 160<y<210 else (240,241,235))
    def chunk(kind,data):
        return struct.pack('!I',len(data))+kind+data+struct.pack('!I',zlib.crc32(kind+data)&0xffffffff)
    path.write_bytes(b'\x89PNG\r\n\x1a\n'+chunk(b'IHDR',struct.pack('!2I5B',w,h,8,2,0,0,0))+
                     chunk(b'IDAT',zlib.compress(pixels))+chunk(b'IEND',b''))


def main():
    folder=ROOT/'.pulse'/f'partner-live-check-{int(time.time())}'
    folder.mkdir(parents=True)
    png(folder/'generated.png')
    checks=[('note','Maybe make the Save button less prominent. This is an idea, not a decision.'),
            ('answer','What change did I just suggest? Please answer me directly.')]
    history=[]
    for index,(kind,text) in enumerate(checks):
        note={'id':f'input-{index}','at_ms':100+index,'text':text,'author':'You','kind':'Idea',
              'frame_id':'generated','point':[0.25,0.75],'resolved':False,'source':'generated check'}
        history.append(note)
        request={'mode':'reply','current_turn_note_ids':[note['id']],'current_turn_stroke_ids':[],
            'session':{'notes':history,'quick_summary':'- Maybe reduce the Save button prominence; tentative.' if index else '',
                'captures':[{'id':'generated','image':'generated.png','at_ms':100,'origin':[0,0],'size':[400,240],
                    'cursor':[100,180],'window':'Generated review fixture',
                    'elements':[{'name':'Save','role':'button','automation_id':'save','rect':[50,160,180,210]}]}]},
            'visual_evidence':[{'frame_id':'generated','image':'generated.png','annotated':False}]}
        path=folder/f'{kind}.json';path.write_text(json.dumps(request),encoding='utf-8')
        value=run(path)
        (folder/f'{kind}.result.json').write_text(json.dumps(value,ensure_ascii=False,indent=2),encoding='utf-8')
        assert value['recap']
        if kind=='answer':
            assert value['intervention']=='answer',value
            assert value['message']
        print(json.dumps({'check':kind,'model':value['model'],'intervention':value['intervention'],
            'message':value['message'],'metrics':value['metrics']},ensure_ascii=False))
    print(f'Generated-only checks saved in {folder}')


if __name__=='__main__':
    main()
