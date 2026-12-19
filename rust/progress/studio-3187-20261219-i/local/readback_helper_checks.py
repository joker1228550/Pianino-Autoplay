"""Small synthetic controls for workspace readback helpers; no PE or CI calls."""
import ast
import contextlib
import copy
import io
import json
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import unittest
import zlib

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT))
import i_artifact_readback as common
import i_finalize_evidence as finalizer
import i_prepare_setup as prepare
import i_setup_readback as setup

COMMIT = '1' * 40
SETUP_COMMIT = '2' * 40
RUN_ID = 12345


def write_json(path, value):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(value) + '\n', encoding='utf-8')


def workflow(kind='native', commit=COMMIT):
    path, names = common.WORKFLOWS[kind]
    run = dict(id=RUN_ID, path=path, head_sha=commit, head_branch=common.BRANCH,
        repository=dict(full_name=common.REPOSITORY, id=1306090009),
        run_attempt=1, status='completed', conclusion='success',
        html_url='https://example.invalid/synthetic-control')
    jobs = dict(total_count=len(names), jobs=[dict(id=100+index, name=name,
        run_id=RUN_ID, head_sha=commit, run_attempt=1, status='completed', conclusion='success')
        for index, name in enumerate(names)])
    return run, jobs


def metadata(run, kind='native'):
    return dict(id=987, name=f'{common.ARTIFACT_NAMES[kind]}-{run["id"]}-{run["run_attempt"]}',
        size_in_bytes=37, digest='sha256:' + '3' * 64, expires_at='2027-01-01T00:00:00Z',
        workflow_run=dict(id=run['id'], repository_id=run['repository']['id'],
            head_repository_id=run['repository']['id'], head_branch=run['head_branch'], head_sha=run['head_sha']))


def png(index):
    def chunk(kind, data):
        return struct.pack('>I', len(data)) + kind + data + struct.pack('>I', zlib.crc32(kind + data))
    header = struct.pack('>IIBBBBB', 2, 2, 8, 2, 0, 0, 0)
    pixels = b''.join(b'\0' + bytes((index, 23, 47)) * 2 for _ in range(2))
    return b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', header) + chunk(b'IDAT', zlib.compress(pixels)) + chunk(b'IEND', b'')


def visual_fixture(root, scope='application'):
    count, prefix, artifact_name, commit_key, commit, review_names = {
        'application': (6, 'window/catalog-transfer/', 'i-native', 'source_commit', COMMIT,
            ('i-root-ui-review.json', 'i-ui-review.json')),
        'setup': (8, 'proof/ui/', 'i-setup', 'setup_commit', SETUP_COMMIT,
            ('i-setup-root-ui-review.json', 'i-setup-ui-review.json')),
    }[scope]
    artifact_root = root/artifact_name
    captures = []
    for index in range(count):
        name = f'{prefix}synthetic-{index}.png'
        path = artifact_root/name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(png(index))
        captures.append(dict(**common.record(path, name), width=2, height=2,
            root_reviewed=True, independently_reviewed=True))
    report = dict(schema=f'pianino.studio3187.block-i-{scope}-readback.v1',
        **{commit_key:commit}, passed=True, visual_review_complete=True, captures=captures)
    reviews = {}
    for reviewer, name in zip(('root', 'independent'), review_names):
        path = root/name
        write_json(path, dict(schema=common.VISUAL_SCHEMA, source_commit=commit, reviewer=reviewer,
            scope=scope, passed=True, blocking_findings=[], captures=[
                {**{key:row[key] for key in ('file','bytes','sha256')}, 'reviewed':True,
                    'notes':'Synthetic helper-control image; no human/native acceptance.'} for row in captures]))
        reviews[reviewer] = path
    return report, artifact_root, reviews


class WorkflowChecks(unittest.TestCase):
    def test_native_exact_one_job(self):
        run, jobs = workflow()
        checked = common.completed_workflow(run, jobs, COMMIT, 'native')
        self.assertEqual((checked['run_id'], checked['attempt'], len(checked['jobs'])), (RUN_ID, 1, 1))

    def test_setup_exact_two_jobs(self):
        run, jobs = workflow('setup', SETUP_COMMIT)
        checked = common.completed_workflow(run, jobs, SETUP_COMMIT, 'setup')
        self.assertEqual({j['name'] for j in checked['jobs']}, {'windows', 'readback'})

    def test_wrong_workflow_fails(self):
        run, jobs = workflow()
        run['path'] = common.WORKFLOWS['setup'][0]
        with self.assertRaises(AssertionError): common.completed_workflow(run, jobs, COMMIT, 'native')

    def test_foreign_source_repository_branch_attempt_or_failed_run(self):
        for key, bad in [('head_sha', '4'*40), ('head_branch', 'another'), ('run_attempt', 2),
                         ('status', 'in_progress'), ('conclusion', 'failure')]:
            with self.subTest(field=key):
                run, jobs = workflow()
                run[key] = bad
                with self.assertRaises(AssertionError): common.completed_workflow(run, jobs, COMMIT, 'native')
        run, jobs = workflow()
        run['repository']['full_name'] = 'elsewhere/repository'
        with self.assertRaises(AssertionError): common.completed_workflow(run, jobs, COMMIT, 'native')

    def test_unbound_job_fields_fail(self):
        for key, bad in [('run_id', 67890), ('head_sha', '4'*40), ('run_attempt', 2),
                         ('name', 'irrelevant'), ('status', 'in_progress'), ('conclusion', 'failure')]:
            with self.subTest(field=key):
                run, jobs = workflow()
                jobs['jobs'][0][key] = bad
                with self.assertRaises(AssertionError): common.completed_workflow(run, jobs, COMMIT, 'native')

    def test_truncated_or_extra_jobs_fail(self):
        run, jobs = workflow('setup', SETUP_COMMIT)
        jobs['jobs'].pop()
        with self.assertRaises(AssertionError): common.completed_workflow(run, jobs, SETUP_COMMIT, 'setup')
        run, jobs = workflow()
        jobs['jobs'].append(copy.deepcopy(jobs['jobs'][0]))
        jobs['total_count'] = 2
        with self.assertRaises(AssertionError): common.completed_workflow(run, jobs, COMMIT, 'native')

    def test_raw_list_still_requires_job_identity(self):
        run, jobs = workflow()
        self.assertEqual(common.completed_workflow(run, jobs['jobs'], COMMIT, 'native')['run_id'], RUN_ID)
        del jobs['jobs'][0]['head_sha']
        with self.assertRaises(KeyError): common.completed_workflow(run, jobs['jobs'], COMMIT, 'native')

    def test_artifact_bound_to_native_and_setup_kinds(self):
        for kind in ('native', 'setup', 'setup-kit'):
            flow = 'native' if kind == 'native' else 'setup'
            run, jobs = workflow(flow)
            checked = common.completed_workflow(run, jobs, COMMIT, flow)
            self.assertEqual(common.artifact_binding(metadata(run, kind), checked, kind)['id'], 987)

    def test_artifact_foreign_run_source_repository_and_branch_fail(self):
        run, jobs = workflow()
        checked = common.completed_workflow(run, jobs, COMMIT, 'native')
        for key, bad in [('id', 67890), ('head_sha', '4'*40), ('repository_id', 17),
                         ('head_repository_id', 18), ('head_branch', 'another')]:
            with self.subTest(field=key):
                item = metadata(run)
                item['workflow_run'][key] = bad
                with self.assertRaises(AssertionError): common.artifact_binding(item, checked, 'native')

    def test_artifact_name_attempt_and_kind_fail(self):
        run, jobs = workflow()
        checked = common.completed_workflow(run, jobs, COMMIT, 'native')
        item = metadata(run)
        item['name'] = item['name'][:-1] + '2'
        with self.assertRaises(AssertionError): common.artifact_binding(item, checked, 'native')
        with self.assertRaises(AssertionError): common.artifact_binding(metadata(run, 'setup'), checked, 'setup')

    def test_exact_h_to_i_pins_and_changed_run_attempt(self):
        run, jobs = workflow()
        checked = common.completed_workflow(run, jobs, COMMIT, 'native')
        app = dict(source_commit=COMMIT, portable=dict(sha256='5'*64))
        slots = dict(A=copy.deepcopy(common.VERIFIED_H_PIN), B=dict(commit=COMMIT,
            portable_sha256='5'*64, run_id=RUN_ID, run_attempt=1, sequence=11))
        common.checked_setup_pins(slots, app, checked)
        for key, bad in [('run_id', 67890), ('run_attempt', 2), ('portable_sha256', '6'*64), ('commit','4'*40)]:
            with self.subTest(field=key):
                changed = copy.deepcopy(slots)
                changed['B'][key] = bad
                with self.assertRaises(AssertionError): common.checked_setup_pins(changed, app, checked)


class VisualChecks(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory(prefix='i-readback-visual-', dir=ROOT/'i-local')
        self.root = Path(self.temp.name)
        self.report, self.artifacts, self.reviews = visual_fixture(self.root)

    def tearDown(self):
        self.temp.cleanup()

    def verify(self):
        return common.visual_reviews(self.report, self.artifacts, self.reviews, 'application')

    def change_review(self, change):
        path = self.reviews['independent']
        value = json.loads(path.read_bytes())
        change(value)
        write_json(path, value)

    def test_actual_six_pngs_and_two_reviews(self):
        result = self.verify()
        self.assertEqual((result['root_reviewed'], result['independently_reviewed'], result['blocking_findings']), (6,6,0))

    def test_four_reviews_derive_fourteen_each(self):
        report, artifact, _ = visual_fixture(self.root, 'setup')
        result = finalizer.reviewed_visuals(self.report, report, self.artifacts, artifact, self.root)
        self.assertEqual((result['application_pngs'], result['setup_pngs'], result['root_reviewed'], result['independently_reviewed']), (6,8,14,14))
        self.assertEqual(len(result['reviews']), 4)

    def test_png_changed_after_readback_rejected(self):
        (self.artifacts/self.report['captures'][0]['file']).write_bytes(png(98))
        with self.assertRaises(AssertionError): self.verify()

    def test_readback_and_png_rebound_without_review_rejected(self):
        row = self.report['captures'][0]
        path = self.artifacts/row['file']
        path.write_bytes(png(98))
        row.update(common.record(path, row['file']))
        with self.assertRaises(AssertionError): self.verify()

    def test_review_hash_changed_rejected(self):
        self.change_review(lambda value:value['captures'][0].update(sha256='0'*64))
        with self.assertRaises(AssertionError): self.verify()

    def test_failed_or_wrong_schema_source_scope_reviewer_rejected(self):
        original = self.reviews['independent'].read_bytes()
        for key, bad in [('schema','old'), ('source_commit','4'*40), ('scope','setup'), ('reviewer','root'), ('passed',False)]:
            with self.subTest(field=key):
                self.reviews['independent'].write_bytes(original)
                self.change_review(lambda value:value.update({key:bad}))
                with self.assertRaises(AssertionError): self.verify()

    def test_blocking_findings_rejected_despite_passed(self):
        self.change_review(lambda value:value.update(blocking_findings=['Clipped button.']))
        with self.assertRaises(AssertionError): self.verify()

    def test_missing_duplicate_or_foreign_review_images_rejected(self):
        original = self.reviews['independent'].read_bytes()
        changes = [lambda value:value['captures'].pop(),
            lambda value:value['captures'].__setitem__(0, value['captures'][1]),
            lambda value:value['captures'][0].update(file='proof/unrelated.png')]
        for change in changes:
            self.reviews['independent'].write_bytes(original)
            self.change_review(change)
            with self.assertRaises(AssertionError): self.verify()

    def test_unreviewed_or_empty_notes_rejected(self):
        original = self.reviews['independent'].read_bytes()
        for changed in (dict(reviewed=False), dict(notes='  ')):
            self.reviews['independent'].write_bytes(original)
            self.change_review(lambda value:value['captures'][0].update(changed))
            with self.assertRaises(AssertionError): self.verify()

    def test_missing_independent_review_rejected(self):
        del self.reviews['independent']
        with self.assertRaises(AssertionError): self.verify()

    def test_png_dimensions_and_symlink_rejected(self):
        self.report['captures'][0]['width'] = 3
        with self.assertRaises(AssertionError): self.verify()
        self.report['captures'][0]['width'] = 2
        path = self.artifacts/self.report['captures'][0]['file']
        replacement = self.root/'elsewhere.png'
        path.rename(replacement)
        path.symlink_to(replacement)
        with self.assertRaises(AssertionError): self.verify()

    def test_retained_review_change_detected_by_summary_digest(self):
        report, artifact, _ = visual_fixture(self.root, 'setup')
        before = finalizer.reviewed_visuals(self.report, report, self.artifacts, artifact, self.root)
        self.change_review(lambda value:value['captures'][0].update(notes='Different synthetic note.'))
        after = finalizer.reviewed_visuals(self.report, report, self.artifacts, artifact, self.root)
        self.assertNotEqual(before, after)


class SourceChecks(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory(prefix='i-readback-source-', dir=ROOT/'i-local')
        self.root = Path(self.temp.name)
        self.repo = self.root/'isolated-repository'
        self.repo.mkdir()
        self.proof = self.root/'proof'
        self.contents = {'setup.rs': b'fn main() {}\r\n', 'pins.json': b'{"fixture": true}\n'}
        self.manifest = []
        for name, raw in self.contents.items():
            (self.repo/name).write_bytes(raw)
            path = self.proof/'source'/name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(raw)
            self.manifest.append(dict(path=name, **common.record(path, 'source/'+name)))
        self.git('init', '-q')
        self.git('-c', 'core.autocrlf=false', 'add', '.')
        self.git('-c', 'user.name=Helper controls', '-c', 'user.email=controls@example.invalid',
            '-c', 'commit.gpgsign=false', 'commit', '-q', '-m', 'synthetic helper source')
        self.commit = self.git('rev-parse', 'HEAD').decode().strip()

    def tearDown(self):
        self.temp.cleanup()

    def git(self, *args):
        return subprocess.check_output(['git', *args], cwd=self.repo)

    def verify(self):
        return setup.verified_source_manifest(self.repo, self.proof, self.commit, self.manifest, self.contents)

    def test_exact_git_raw_and_checkout_preserve_crlf(self):
        result = self.verify()
        self.assertEqual(result[0]['bytes'], len(self.contents['setup.rs']))
        self.assertEqual(result[0]['sha256'], common.sha(self.contents['setup.rs']))

    def test_retained_bytes_changed_rejected(self):
        (self.proof/'source/setup.rs').write_bytes(b'changed')
        with self.assertRaises(AssertionError): self.verify()

    def test_checkout_changed_rejected(self):
        (self.repo/'setup.rs').write_bytes(b'changed')
        with self.assertRaises(AssertionError): self.verify()

    def test_raw_checkout_manifest_agree_but_git_differs_rejected(self):
        raw = b'fn main() { panic!("changed"); }\r\n'
        (self.repo/'setup.rs').write_bytes(raw)
        path = self.proof/'source/setup.rs'
        path.write_bytes(raw)
        self.manifest[0].update(common.record(path, 'source/setup.rs'))
        with self.assertRaisesRegex(AssertionError, 'Git setup source differs'): self.verify()

    def test_manifest_coverage_and_source_path_rebinding_rejected(self):
        original = copy.deepcopy(self.manifest)
        self.manifest.pop()
        with self.assertRaises(AssertionError): self.verify()
        self.manifest = original
        self.manifest[0]['file'] = 'source/pins.json'
        with self.assertRaises(AssertionError): self.verify()


class PreparationChecks(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory(prefix='i-readback-prepare-', dir=ROOT/'i-local')
        self.root = Path(self.temp.name)
        self.repo = self.root/'isolated-pins'
        self.report, _, self.reviews = visual_fixture(self.root)
        self.report.update(portable=dict(sha256='5'*64, rebuilt_identical_members=8, checked_internal_sha256=7),
            build=dict(commit=COMMIT, catalog_transfer=dict(passed=True,commit=COMMIT), legacy_timing_oracle=dict(cases=216)))
        self.report_path = self.root/'i-application-readback.json'
        write_json(self.report_path, self.report)
        self.run, self.jobs = workflow()
        self.run_path = self.root/'i-native-run.json'
        write_json(self.run_path, self.run)
        write_json(self.root/'i-native-jobs.json', self.jobs)
        write_json(self.root/'i-native-artifact.json', metadata(self.run))
        self.pins = self.repo/'Release3187Package/rust_setup_inputs.json'
        write_json(self.pins, dict(schema='synthetic-control', slots=dict(A={}, B=common.VERIFIED_H_PIN)))
        self.original = self.pins.read_bytes()

    def tearDown(self):
        self.temp.cleanup()

    def invoke(self):
        with contextlib.redirect_stdout(io.StringIO()):
            return prepare.prepare(self.repo, self.report_path, self.run_path)

    def test_valid_preparation_derives_exact_b_and_preserves_a(self):
        pins = self.invoke()
        self.assertEqual(pins['slots']['A'], common.VERIFIED_H_PIN)
        self.assertEqual(pins['slots']['B']['run_id'], RUN_ID)
        self.assertEqual(pins['slots']['B']['sequence'], 11)

    def test_wrong_workflow_never_writes_pins(self):
        self.run['path'] = common.WORKFLOWS['setup'][0]
        write_json(self.run_path, self.run)
        with self.assertRaises(AssertionError): self.invoke()
        self.assertEqual(self.pins.read_bytes(), self.original)

    def test_foreign_artifact_never_writes_pins(self):
        value = metadata(self.run)
        value['workflow_run']['id'] += 1
        write_json(self.root/'i-native-artifact.json', value)
        with self.assertRaises(AssertionError): self.invoke()
        self.assertEqual(self.pins.read_bytes(), self.original)

    def test_boolean_claim_without_review_never_writes_pins(self):
        self.reviews['independent'].unlink()
        with self.assertRaises(AssertionError): self.invoke()
        self.assertEqual(self.pins.read_bytes(), self.original)


class SyntaxChecks(unittest.TestCase):
    def test_four_helpers_ast(self):
        for name in ('i_artifact_readback.py','i_prepare_setup.py','i_setup_readback.py','i_finalize_evidence.py'):
            with self.subTest(file=name): ast.parse((ROOT/name).read_bytes(), filename=name)


if __name__ == '__main__':
    unittest.main(verbosity=2)
