"""Advance setup pins only from an already verified application readback."""
import argparse,json
from pathlib import Path
p=argparse.ArgumentParser()
p.add_argument('repo',type=Path)
p.add_argument('application_report',type=Path)
p.add_argument('run_id',type=int)
a=p.parse_args()
report=json.loads(a.application_report.read_bytes())
assert report['schema']=='pianino.studio3187.block-g-application-readback.v1' and report['passed'] is True
assert report['portable']['rebuilt_identical_members']==8 and report['portable']['checked_internal_sha256']==7
path=a.repo/'Release3187Package/rust_setup_inputs.json'
pins=json.loads(path.read_bytes())
old=pins['slots']['B']
assert old==dict(commit='68a1af1e2d9355ea6c19e3118acf8fdf899534a6',portable_sha256='5a792d51c9a0409d530fdaddfeb12904d26046bfc237e6b5825b6f365e684fc6',run_id=50495024874,run_attempt=1,sequence=8)
pins['slots']={'A':old,'B':dict(commit=report['source_commit'],portable_sha256=report['portable']['sha256'],run_id=a.run_id,run_attempt=1,sequence=9)}
trial=a.repo/'.github/scripts/rust_setup_trial.py'
s=trial.read_text()
assert s.count('proof.common.fixture_files()')==1
s=s.replace('one synthetic five-file profile','one synthetic six-file profile').replace('proof.common.fixture_files()','proof.fixture_files()')
reader=a.repo/'.github/scripts/rust_setup_receipt.py'
r=reader.read_text()
assert r.count('fixture = common.fixture_files()')==1
anchor='def flags(value):\n'
assert r.count(anchor)==1
added='''def fixture_files():
    """Retain the Studio listening preference through A → B → A as exact bytes."""
    return {**common.fixture_files(),
            common.PROFILE + "/playback-settings.v1": b"PNPLAY1\\0\\x01"}


'''
r=r.replace(anchor,added+anchor).replace('fixture = common.fixture_files()','fixture = fixture_files()')
needle='profile_snapshots=len(expected_profiles), native_pngs=8, tests=32, neon=appearance,'
assert r.count(needle)==1
r=r.replace(needle,'profile_snapshots=len(expected_profiles), profile_files=len(fixture),\n                playback_setting_preserved=True, native_pngs=8, tests=32, neon=appearance,')
trial.write_text(s)
reader.write_text(r)
path.write_text(json.dumps(pins,ensure_ascii=False,indent=2)+'\n')
print(json.dumps(pins,ensure_ascii=False))
