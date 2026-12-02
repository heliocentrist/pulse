"""No-op in the main app; explicit bridge to the separately built prototype."""
import importlib
import os
from pathlib import Path
import sys

def module(name):
    if os.environ.get('PULSE_GUIDED_REVIEW')!='1':return None
    path=str(Path(__file__).resolve().parents[2]/'prototypes/guided-review/scripts')
    if path not in sys.path:sys.path.insert(0,path)
    return importlib.import_module(name)

def navigation_extension():return module('review_navigation')
def source_context(session,start,end=None):
    m=module('review_handover');return m.source_context(session,start,end)if m else []
def live_hint(session):
    m=module('review_handover');return m.live_hint(session)if m else None
def sources(session):
    m=module('review_handover');return m.sources(session)if m else []
def navigation_controls(session,note_id=None):
    m=module('review_handover');return m.navigation_controls(session,note_id)if m else []
