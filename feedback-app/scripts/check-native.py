"""Small integration checks for the native-host wire and saved review evidence."""
import json
import struct
import subprocess
from pathlib import Path

root = Path(__file__).resolve().parents[2]
binary = root / 'target/debug/pulse-review.exe'
payload = json.dumps({'active': False, 'title': 'Synthetic DOM fixture', 'elements': [{'role': 'button', 'name': 'Invite'}]}).encode()
result = subprocess.run([str(binary), '--browser-host'], input=struct.pack('<I', len(payload)) + payload, capture_output=True, check=True, timeout=10)
length = struct.unpack('<I', result.stdout[:4])[0]
assert json.loads(result.stdout[4:4+length]) == {'ok': True}
context = json.loads((root/'.pulse/review-browser.json').read_text(encoding='utf-8'))
assert context['elements'][0]['name'] == 'Invite' and context['active'] is False

session = json.loads((root/'.pulse/review-poc-check/session.json').read_text(encoding='utf-8'))
assert any(n['author'] == 'Agent' and n['frame_id'] == 'frame-synthetic' for n in session['notes'])
assert any(len(s['points']) > 1 for s in session['strokes'])
assert any(n['author'] == 'You' and n['point'] for n in session['notes'])
print('Native Messaging framing, actual agent pin, user pin and drawn stroke verified.')
