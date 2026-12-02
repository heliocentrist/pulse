"""Generate synthetic review evidence, then exercise the actual Codex route."""
import json
import subprocess
import sys
import time
from pathlib import Path
from PIL import Image, ImageDraw, ImageFont

root = Path(__file__).resolve().parents[2]
folder = root / '.pulse/review-agent-smoke' / str(time.time_ns())
folder.mkdir(parents=True, exist_ok=True)
image = Image.new('RGB', (1000, 700), '#f4f8f8')
draw = ImageDraw.Draw(image)
font = ImageFont.truetype('C:/Windows/Fonts/segoeui.ttf', 28)
draw.rectangle((100, 80, 900, 620), fill='white')
draw.text((150, 120), 'Invite a teammate', font=font, fill='#183d47')
draw.text((150, 220), 'alex@example.test', font=font, fill='#183d47')
draw.text((150, 300), 'Workspace role: Editor', font=font, fill='#183d47')
draw.rectangle((150, 420, 450, 485), fill='#d1ebe4')
draw.text((175, 430), 'Send invitation', font=font, fill='#183d47')
image.save(folder / 'frame-synthetic.png')
session = {'version':1,'started_at_ms':0,'captures':[{'id':'frame-synthetic','at_ms':1,'image':'frame-synthetic.png','origin':[0,0],'size':[1000,700],'cursor':[250,325],'window':'Synthetic invitation fixture','elements':[{'name':'Workspace role','role':'combo box','automation_id':'role','rect':[150,300,600,345]}],'accessibility_status':'synthetic fixture','browser':None}], 'strokes':[{'frame_id':'frame-synthetic','points':[[.15,.3],[.6,.3]],'tool':'Pen'}], 'notes':[{'id':'note-test','at_ms':2,'frame_id':'frame-synthetic','point':[.3,.45],'text':'Maybe a simpler default would be better. Keep this as an idea, not a decision.','kind':'Idea','author':'You','resolved':False,'element':None,'source':'synthetic fixture'}], 'transcript':[], 'summary':''}
(folder/'session.json').write_text(json.dumps(session),encoding='utf-8')
for mode in ['reply','summary']:
    request = folder / f'{mode}.json'
    output = folder / f'{mode}.result.json'
    request.write_text(json.dumps({'mode':mode,'session':session,'selected_frame':'frame-synthetic'}),encoding='utf-8')
    subprocess.run([str(root/'.venv/Scripts/python.exe'),str(root/'feedback-app/scripts/agent.py'),str(request),str(output)],check=True)
    result=json.loads(output.read_text(encoding='utf-8'))
    assert 'error' not in result,result
    assert result['message']
    if mode=='summary': assert result['summary']
    print(mode+': actual signed-in Codex response saved; tentative input retained for human inspection')
print('Synthetic evidence: ' + str(folder))
