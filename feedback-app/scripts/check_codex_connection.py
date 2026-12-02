"""Generated-only multimodal smoke check; never opens saved review sessions."""
import json
from pathlib import Path
import sys
from PIL import Image,ImageDraw
from openrouter_partner import run
from review_config import options

out=Path(sys.argv[1]);out.mkdir(parents=True,exist_ok=True)
image=Image.new('RGB',(640,360),'#edf0e6');draw=ImageDraw.Draw(image)
draw.text((35,30),'Synthetic Pulse connection test',fill='#292d25')
draw.rounded_rectangle((180,145,460,215),radius=10,fill='#47623b')
draw.text((215,173),'Create a project',fill='white')
path=out/'synthetic.png';image.save(path)
from codex_routing import configure
config=dict(configure(dict(options(),backend='codex')),zdr=True,
    deadline_seconds=60,audit_path=str(out/'model-calls.jsonl'),stage='codex_synthetic_image_check',run_kind='generated_only')
schema={'type':'object','additionalProperties':False,'properties':{'button_text':{'type':'string'}},'required':['button_text']}
value=run(dict(mode='vision',session=dict(notes=[],captures=[]),_wire_context={'task':'Read the text on the green button in this generated fixture.'}),
    [path],'Read the supplied synthetic image and return only the requested JSON. No tools.',schema,config=config,event=lambda _:None)
(out/'result.json').write_text(json.dumps(value,indent=2),encoding='utf-8')
assert value['button_text']=='Create a project',value
print(json.dumps({'passed':True,'provider':value['provider'],'model':value['model'],'metrics':value['metrics']}))
