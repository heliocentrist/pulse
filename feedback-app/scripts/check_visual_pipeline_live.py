"""Two-model live smoke check using a generated UI image, never the desktop or mic."""
import json
import shutil
import sys
import time
from pathlib import Path
from agent import run
from review_config import ROOT


def main():
    folder=ROOT/'.pulse'/f'visual-pipeline-check-{int(time.time())}'
    folder.mkdir(parents=True)
    shutil.copy2(sys.argv[1],folder/'generated.png')
    notes=[]
    for index,text in enumerate([
        "Make the circled button less prominent. This is an idea, not a decision.",
        "What was the label of the circled button? Please answer me directly.",
    ]):
        note=dict(id=f'speech-{index}',at_ms=100+index,author='You',kind='Idea',text=text,frame_id='generated')
        notes.append(note)
        request=dict(mode='reply',current_turn_note_ids=[note['id']],current_turn_stroke_ids=['generated-mark'] if index==0 else [],
            visual_evidence=[dict(frame_id='generated',image='generated.png',annotated=True,stroke_ids=['generated-mark'])],
            session=dict(notes=notes,captures=[dict(id='generated',image='generated.png',at_ms=100,size=[960,640],
                window='Generated review fixture',elements=[])],transcript=[],strokes=[]))
        path=folder/f'turn-{index}.json';path.write_text(json.dumps(request),encoding='utf-8')
        value=run(path)
        (folder/f'turn-{index}.result.json').write_text(json.dumps(value,indent=2),encoding='utf-8')
        if index==0:
            assert value['observations'] and all(n['kind']!='Decision' for n in value['observations']),value
            assert any('export' in n['text'].lower() for n in value['observations']),value
            assert value['visual_routing']['initial_frames']==['generated'],value
            for i,n in enumerate(value['observations']):
                notes.append(dict(n,id=f'item-{i}',at_ms=150,author='Agent'))
        else:
            assert value['intervention']=='answer' and 'export' in value['message'].lower(),value
            assert value['visual_routing']['cache_hits']==1,value
            assert value['visual_routing']['reviewer_image_requests']==0,value
        print(json.dumps(dict(check=index,model=value['model'],message=value['message'],
            items=[n['text'] for n in value['observations']],routing=value['visual_routing'])),flush=True)
    print(f'Generated-only visual checks: {folder}')


if __name__=='__main__': main()
