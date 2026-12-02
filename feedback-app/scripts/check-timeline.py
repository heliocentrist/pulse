"""Live model contract check with generated before/after screens, never the desktop."""
import json
import subprocess
import time
from pathlib import Path
from PIL import Image, ImageDraw, ImageFont

root = Path(__file__).resolve().parents[2]
folder = root / '.pulse/review-timeline-check' / str(time.time_ns())
folder.mkdir(parents=True)
font = ImageFont.truetype('C:/Windows/Fonts/segoeui.ttf', 24)
captures = []
for ident, timestamp, color in [('before', 1_001_000, '#147464'), ('after', 1_006_000, '#df4141')]:
    im = Image.new('RGB', (800, 500), '#f4f7f8')
    d = ImageDraw.Draw(im)
    d.text((70, 65), 'Prototype review: action buttons', font=font, fill='#183d47')
    d.rounded_rectangle((90, 210, 320, 285), radius=12, fill=color)
    d.rounded_rectangle((460, 210, 690, 285), radius=12, fill='#2850b4')
    d.text((125, 230), 'Primary action', font=font, fill='white')
    d.text((495, 230), 'Other action', font=font, fill='white')
    im.save(folder / f'{ident}.png')
    captures.append({'id':ident,'at_ms':timestamp,'image':f'{ident}.png','origin':[0,0],'size':[800,500],'cursor':[220,250],'window':'Generated prototype fixture','elements':[],'accessibility_status':'synthetic','browser':None})
text = 'I prefer the earlier green left button. The red I am seeing now is too loud; keep the blue one as it was. This is a visual direction, not approval to deploy.'
note = {'id':'spoken-direction','at_ms':1_008_000,'frame_id':'before','point':[.25,.5],'text':text,'kind':'Idea','author':'You','resolved':False,'element':None,'source':'simulated speech','in_reply_to':None}
moments = [{'frame_id':c['id'],'at_ms':c['at_ms'],'speech_started_at_ms':1_000_000,'reason':'speech_start' if c['id']=='before' else 'visual_change'} for c in captures]
session = {'version':1,'started_at_ms':1_000_000,'captures':captures,'strokes':[],'notes':[note],
           'transcript':[{'at_ms':1_008_000,'started_at_ms':1_000_000,'ended_at_ms':1_008_000,'text':text,'confidence':.95,'frame_id':'before','note_id':note['id'],'visual_frames':['before','after']}],
           'summary':'','visual_moments':moments,'agent_updates':[],'current_context':None,'interactions':[]}
timeline = [{'note_id':note['id'],'text':text,'started_at_ms':1_000_000,'ended_at_ms':1_008_000,
             'screenshots':[dict(m, image_attached=True, relative_to_speech_start_ms=m['at_ms']-1_000_000) for m in moments]}]
for mode in ['reply','summary','artifact']:
    request = {'mode':mode,'session':session,'selected_frame':'after','response_to':None,'interaction_context':None,
               'current_turn_note_ids':[note['id']],'current_turn_stroke_ids':[],
               'visual_evidence':[{'frame_id':c['id'],'image':c['image'],'annotated':False} for c in captures],
               'visual_timeline':timeline,'deliverable':'Ticket drafts' if mode=='artifact' else None}
    inp=folder/f'{mode}.json';out=folder/f'{mode}.result.json'
    inp.write_text(json.dumps(request),encoding='utf-8')
    subprocess.run([str(root/'.venv/Scripts/python.exe'),str(root/'feedback-app/scripts/agent.py'),str(inp),str(out)],check=True)
    result=json.loads(out.read_text(encoding='utf-8'))
    assert 'error' not in result,result
    assert result['message']
    assert result['question_answered'] is False
    if mode=='reply':
        reading=(result['message']+' '+result['recap']).lower()
        assert 'green' in reading and 'blue' in reading,result
        print('Timed before/after interpretation: '+result['message'])
    else:
        assert result['summary']
        print(mode+': generated successfully from timed review evidence')
print('Generated evidence: '+str(folder))
