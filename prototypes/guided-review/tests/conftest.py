import os
import sys
from pathlib import Path
ROOT=Path(__file__).resolve().parents[3]
sys.path[:0]=[str(ROOT/'feedback-app/scripts'),str(ROOT/'prototypes/guided-review/scripts')]
os.environ['PULSE_GUIDED_REVIEW']='1'
