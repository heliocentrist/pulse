import base64
import hashlib
import io
import json
from PIL import Image,ImageDraw
import agent
import model_images
import openrouter_partner
import visual_context

def screenshot(tmp_path,size=(1920,1080)):
    path=tmp_path/'frame.png';image=Image.new('RGB',size,'white')
    ImageDraw.Draw(image).line([(size[0]//4,0),(size[0]//4,size[1]-1)],fill='red',width=8)
    image.save(path);return path

def test_model_upload_is_960_with_proportions_ink_and_original_intact(tmp_path):
    path=screenshot(tmp_path);original=path.read_bytes()
    encoded,stats=model_images.encode(path,{})
    with Image.open(io.BytesIO(encoded)) as image:
        assert image.size==(960,540)
        red=image.getpixel((240,270));assert red[0]>220 and red[1]<40
    assert path.read_bytes()==original and stats['resized']
    assert stats['original_size']==[1920,1080] and stats['sent_size']==[960,540]

def test_small_window_is_not_upscaled_and_portrait_keeps_aspect(tmp_path):
    path=screenshot(tmp_path,(700,500));data,stats=model_images.encode(path,{})
    assert data==path.read_bytes() and not stats['resized']
    path=screenshot(tmp_path,(1080,1920));data,stats=model_images.encode(path,{})
    assert stats['sent_size']==[540,960]

def test_explicit_detail_request_delivers_original_without_changing_default(tmp_path):
    path=screenshot(tmp_path);stats=[]
    req=dict(mode='reply',session=dict(notes=[],captures=[]),_original_image_names=[path.name])
    cfg=dict(model='fixture',providers=['fixture'],zdr=True)
    body=openrouter_partner.body(req,[path],agent.INSTRUCTIONS,agent.SCHEMA,cfg,stats)
    block=next(b for b in body['messages'][1]['content'] if b['type']=='image_url')
    data=base64.b64decode(block['image_url']['url'].split(',',1)[1])
    assert data==path.read_bytes() and stats[0]['explicit_original']
    assert model_images.encode(path,{})[1]['sent_size']==[960,540]

def test_resolution_policy_invalidates_visual_caption_cache(tmp_path):
    path=screenshot(tmp_path);cfg=dict(model='fixture',providers=['fixture'],zdr=True)
    assert visual_context._key(path,dict(cfg,model_image_max_edge=960))!=visual_context._key(path,dict(cfg,model_image_max_edge=1280))

def test_api_body_sends_resized_pixels_and_delivery_metadata(tmp_path):
    path=screenshot(tmp_path);cfg=dict(model='fixture',providers=['fixture'],zdr=True);stats=[]
    body=openrouter_partner.body(dict(mode='reply',session=dict(notes=[],captures=[])),[path],agent.INSTRUCTIONS,agent.SCHEMA,cfg,stats)
    content=body['messages'][1]['content'];block=next(b for b in content if b['type']=='image_url')
    with Image.open(io.BytesIO(base64.b64decode(block['image_url']['url'].split(',',1)[1]))) as image:assert image.size==(960,540)
    assert any('Attachment delivery' in b.get('text','') for b in content)
    assert stats[0]['sent_size']==[960,540]


