import os
import sys
from pathlib import Path
sys.path.insert(0,str(Path(__file__).resolve().parents[1]/'scripts'))
os.environ['PULSE_GUIDED_REVIEW']='0'

sys.path.insert(0,str(Path(__file__).resolve().parent))
