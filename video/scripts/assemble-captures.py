"""Combine retained opening frames with the isolated astronomy take."""
import json
from pathlib import Path
root=Path(__file__).resolve().parents[1]
base=json.loads((root/'src/demo.json').read_text())
astro=json.loads((root/'src/astro-v3.json').read_text())
opening=[t for t in base if t['name'] in ('launch','prompt','setup')]
for t in opening:
 for f in t['frames']:
  if '/' not in f['file']:f['file']='demo/'+f['file']
for t in astro:
 for f in t['frames']:
  if '/' not in f['file']:f['file']='astronomy-v3/'+f['file']
assert any(t['name']=='results' and t['frames'] for t in astro),'Capture has not finished'
(root/'src/demo.json').write_text(json.dumps(opening+astro))
for t in opening+astro:
 for f in t['frames']:assert (root/'public'/f['file']).is_file(),f['file']
print('Assembled astronomy edit source frames')
