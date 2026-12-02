"""Model-bound copies only. Preserve the original screenshot and coordinate system."""
import io
from pathlib import Path
from PIL import Image

VERSION='model-png-v1'
DEFAULT_EDGE=960

def policy(config):
    edge=int(config.get('model_image_max_edge',DEFAULT_EDGE))
    if edge!=0 and not 256<=edge<=4096:raise ValueError('model_image_max_edge must be 0 or between 256 and 4096')
    return [VERSION,edge]

def encode(path,config,original=False):
    edge=0 if original else policy(config)[1]
    source=Path(path).read_bytes()
    with Image.open(io.BytesIO(source)) as image:
        size=image.size
        if image.format!='PNG':raise ValueError('Review evidence must be a PNG screenshot')
        if edge and max(size)>edge:
            image=image.convert('RGBA' if image.mode=='RGBA' or 'transparency' in image.info else 'RGB')
            image.thumbnail((edge,edge),Image.Resampling.LANCZOS)
            sent_size=image.size
            output=io.BytesIO();image.save(output,format='PNG',compress_level=3)
            data=output.getvalue()
        else:data=source;sent_size=size
    return data,dict(original_size=list(size),sent_size=list(sent_size),original_bytes=len(source),sent_bytes=len(data),resized=sent_size!=size,explicit_original=original)
