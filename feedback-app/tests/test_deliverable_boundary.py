"""The main workers load without optional browser or archived experiment code."""
import os
from pathlib import Path
import subprocess
import sys

def test_feedback_workers_do_not_load_prototype_or_experiments(tmp_path):
    scripts=Path(__file__).resolve().parents[1]/'scripts'
    env=dict(os.environ,PYTHONPATH=str(scripts),PULSE_GUIDED_REVIEW='0')
    code="""
import importlib.abc,sys
class MainOnly(importlib.abc.MetaPathFinder):
    def find_spec(self,name,path=None,target=None):
        if name.split('.')[0]in {'playwright','review_handover','review_navigation','direct_context','semantic_context','scene_context','incremental_context','selective_visuals','cleanup_review'}:
            raise AssertionError('Optional dependency imported: '+name)
sys.meta_path.insert(0,MainOnly())
import agent,final_report,review_dialogue,optional_review
assert optional_review.navigation_extension()is None
wire=review_dialogue.context(dict(speech=[],guided_review={'scenarios':[{'id':'extra'}]}))
assert 'guided_review'not in wire
assert set(review_dialogue.SCHEMA['properties'])=={'answer','question'}
"""
    subprocess.run([sys.executable,'-c',code],cwd=tmp_path,env=env,check=True,capture_output=True,text=True)
