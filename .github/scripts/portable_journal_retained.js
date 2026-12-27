// Retained C12 Portable only. No build, legacy source recovery or music request.
const REPOSITORY = 'joker1228550/Pianino-Autoplay';

function validateInputs(inputs, repository) {
  if (repository !== REPOSITORY || !inputs || typeof inputs !== 'object') {
    throw Error('Wrong retained journal repository/input');
  }
  const wanted = ['producer_run', 'producer_attempt', 'source_commit', 'artifact_id', 'portable_sha256'];
  if (Object.keys(inputs).sort().join('|') !== wanted.sort().join('|')) throw Error('Unexpected dispatch input');
  const number = (name, limit) => {
    const raw = inputs[name];
    if (typeof raw !== 'string' || !/^[1-9][0-9]{0,15}$/.test(raw)) throw Error('Positive numeric input required: ' + name);
    const value = Number(raw);
    if (!Number.isSafeInteger(value) || value >= limit) throw Error('Numeric input out of bounds: ' + name);
    return value;
  };
  const source = inputs.source_commit, sha = inputs.portable_sha256;
  if (typeof source !== 'string' || !/^[a-f0-9]{40}$/.test(source) || /^0+$/.test(source) ||
      typeof sha !== 'string' || !/^[a-f0-9]{64}$/.test(sha) || /^0+$/.test(sha)) {
    throw Error('Exact product and Portable SHA pins required');
  }
  return {producer_run: number('producer_run', 2 ** 53), producer_attempt: number('producer_attempt', 1000),
    source_commit: source, artifact_id: number('artifact_id', 2 ** 53), portable_sha256: sha};
}

module.exports = async ({github, context, core, inputs}) => {
  const {owner, repo} = context.repo;
  // This is deliberately before any file access, shell command or REST call.
  const pin = validateInputs(inputs === undefined ? context.payload.inputs : inputs, `${owner}/${repo}`);
  if (typeof context.sha !== 'string' || !/^[a-f0-9]{40}$/.test(context.sha) || /^0+$/.test(context.sha)) {
    throw Error('Exact controller commit required');
  }
  const {data: run} = await github.request('GET /repos/{owner}/{repo}/actions/runs/{run_id}/attempts/{attempt_number}', {
    owner, repo, run_id: pin.producer_run, attempt_number: pin.producer_attempt
  });
  if (run.id !== pin.producer_run || run.run_attempt !== pin.producer_attempt || run.head_sha !== pin.source_commit ||
      !/^[a-f0-9]{40}$/.test(run.head_commit?.tree_id || '') || run.path !== '.github/workflows/pianino-c9.yml' ||
      run.status !== 'completed' || run.repository?.full_name !== REPOSITORY ||
      run.head_repository?.full_name !== REPOSITORY) throw Error('Wrong published C12 producer identity');
  const jobs = await github.paginate('GET /repos/{owner}/{repo}/actions/runs/{run_id}/attempts/{attempt_number}/jobs', {
    owner, repo, run_id: pin.producer_run, attempt_number: pin.producer_attempt, per_page: 100
  });
  if (jobs.length > 100 || jobs.some(j => !Number.isSafeInteger(j.id) || j.id <= 0 || typeof j.name !== 'string' || j.status !== 'completed') ||
      new Set(jobs.map(j => j.id)).size !== jobs.length) throw Error('Ambiguous producer jobs');
  jobs.sort((a, b) => a.id - b.id);
  for (const name of ['native-build', 'native-portable', 'portable-readback']) {
    const found = jobs.filter(j => j.name === name);
    if (found.length !== 1 || found[0].status !== 'completed' || found[0].conclusion !== 'success') {
      throw Error('Published candidate gate is not successful: ' + name);
    }
  }
  const {data: listing} = await github.rest.actions.listWorkflowRunArtifacts({owner, repo, run_id: pin.producer_run, per_page: 100});
  const name = `pianino-c9-portable-${pin.source_commit}-${pin.producer_run}-${pin.producer_attempt}`;
  const matches = listing.artifacts.filter(a => a.name === name);
  if (listing.total_count > 100 || matches.length !== 1) throw Error('Exact retained Portable artifact absent or ambiguous');
  const artifact = matches[0];
  if (artifact.id !== pin.artifact_id || artifact.expired !== false ||
      !Number.isSafeInteger(artifact.size_in_bytes) || artifact.size_in_bytes <= 0 || artifact.size_in_bytes > 2 ** 30 ||
      !/^sha256:[a-f0-9]{64}$/.test(artifact.digest || '') || artifact.workflow_run?.id !== pin.producer_run ||
      artifact.workflow_run?.head_sha !== pin.source_commit) throw Error('Retained artifact identity/size/digest differs');
  const response = await github.rest.actions.downloadArtifact({owner, repo, artifact_id: artifact.id, archive_format: 'zip'});
  const fs = require('fs'), path = require('path'), crypto = require('crypto');
  const bytes = Buffer.from(response.data);
  if (bytes.length !== artifact.size_in_bytes || `sha256:${crypto.createHash('sha256').update(bytes).digest('hex')}` !== artifact.digest) {
    throw Error('Downloaded original artifact bytes changed');
  }
  const root = path.join(process.env.RUNNER_TEMP, 'journal-retained-input');
  fs.mkdirSync(root);
  fs.writeFileSync(path.join(root, 'producer-artifact.zip'), bytes, {flag: 'wx'});
  const metadata = {schema: 'pianino.journal-soak.producer.v1', repository: REPOSITORY,
    controller_commit: context.sha, inputs: pin,
    run: {id: run.id, run_attempt: run.run_attempt, head_sha: run.head_sha, tree_id: run.head_commit.tree_id,
      path: run.path, status: run.status, conclusion: run.conclusion,
      repository: run.repository.full_name, head_repository: run.head_repository.full_name},
    jobs: jobs.map(j => ({id: j.id, name: j.name, status: j.status, conclusion: j.conclusion})),
    artifact: {id: artifact.id, name: artifact.name, size_in_bytes: artifact.size_in_bytes, digest: artifact.digest,
      expired: artifact.expired, workflow_run: {id: artifact.workflow_run.id, head_sha: artifact.workflow_run.head_sha}}};
  fs.writeFileSync(path.join(root, 'producer-api.json'), JSON.stringify(metadata, null, 2) + '\n', {flag: 'wx'});
  core.setOutput('product_commit', pin.source_commit);
  core.setOutput('portable_sha256', pin.portable_sha256);
  core.info(`Bound already-verified C12 artifact ${artifact.id}, source ${pin.source_commit}; no rebuild.`);
};
module.exports.validateInputs = validateInputs;
