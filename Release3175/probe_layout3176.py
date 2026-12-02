import argparse
from pathlib import Path
from native_validation3175 import run_gate
p = argparse.ArgumentParser()
p.add_argument('--root', type=Path, required=True)
args = p.parse_args()
results = []
for index in range(1):
    name = 'layout-probe-' + str(index + 1)
    results.append(run_gate(args.root, name, ('--studio-playback-layout3124', '{output}'), 100, gui=True))
    for line in (args.root / 'Evidence/Gates' / name / 'run.log').read_text(encoding='utf-8-sig').splitlines():
        if line.startswith(('PREVIEW_LAYOUT', 'PREVIEW_ACTION_ROW', 'PREVIEW_GEOMETRY_CHANGED', 'NATIVE_NOTATION_FONT', 'FAIL', 'RESULT')):
            print(line, flush=True)
raise SystemExit(0 if all(item['passed'] for item in results) else 1)
