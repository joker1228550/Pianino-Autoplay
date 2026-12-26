// Immutable C4 assets for R2. The R2 application binaries are built separately.
module.exports = async ({github, context, core}) => {
  const fs = require('fs'), path = require('path'), crypto = require('crypto');
  const pin = JSON.parse(fs.readFileSync('rust/baseline/unified-r2-assets.json', 'utf8'));
  if (pin.binding_state !== 'bound' || pin.schema !== 'pianino.retained-c4.inputs.v1') {
    throw Error('Retained C4 input is unbound');
  }
  const p = pin.producer, {owner, repo} = context.repo;
  if (`${owner}/${repo}` !== pin.repository) throw Error('Wrong proof repository');
  const {data: run} = await github.request('GET /repos/{owner}/{repo}/actions/runs/{run_id}/attempts/{attempt_number}', {
    owner, repo, run_id: p.run_id, attempt_number: p.run_attempt
  });
  if (run.id !== p.run_id || run.run_attempt !== p.run_attempt || run.head_sha !== pin.source_commit ||
      run.head_commit?.tree_id !== pin.source_tree || run.path !== p.workflow_path ||
      run.status !== 'completed' || run.conclusion !== 'success' ||
      run.repository?.full_name !== pin.repository || run.head_repository?.full_name !== pin.repository) {
    throw Error('Pinned producer is not the exact successful M0 run');
  }
  const jobs = await github.paginate('GET /repos/{owner}/{repo}/actions/runs/{run_id}/attempts/{attempt_number}/jobs', {
    owner, repo, run_id: p.run_id, attempt_number: p.run_attempt, per_page: 100
  });
  const native = jobs.filter(j => j.name === 'verify');
  if (jobs.length > 100 || native.length !== 1 || native[0].id !== p.native_job_id ||
      native[0].status !== 'completed' || native[0].conclusion !== 'success' ||
      jobs.some(j => j.status !== 'completed' || !['success', 'skipped'].includes(j.conclusion))) {
    throw Error('Actual successful native M0 job absent, ambiguous, or another producer job failed');
  }
  const {data: listing} = await github.rest.actions.listWorkflowRunArtifacts({owner, repo, run_id: p.run_id, per_page: 100});
  const found = listing.artifacts.filter(a => a.name === p.artifact_name);
  if (listing.total_count > 100 || found.length !== 1) throw Error('Exact artifact absent or ambiguous');
  const a = found[0];
  if (a.id !== p.artifact_id || a.size_in_bytes !== p.artifact_bytes || a.digest !== `sha256:${p.artifact_sha256}` ||
      a.expired !== false || a.workflow_run?.id !== p.run_id || a.workflow_run?.head_sha !== pin.source_commit) {
    throw Error('Pinned artifact metadata changed');
  }
  const response = await github.rest.actions.downloadArtifact({owner, repo, artifact_id: a.id, archive_format: 'zip'});
  const bytes = Buffer.from(response.data);
  if (bytes.length !== p.artifact_bytes || crypto.createHash('sha256').update(bytes).digest('hex') !== p.artifact_sha256) {
    throw Error('Downloaded original artifact bytes changed');
  }
  const root = path.join(process.env.RUNNER_TEMP, 'unified-r2-assets');
  fs.mkdirSync(root);
  fs.writeFileSync(path.join(root, 'source-artifact.zip'), bytes, {flag: 'wx'});
  const metadata = {
    schema: 'pianino.retained-c4.producer.v1', repository: pin.repository, proof_commit: context.sha,
    run: {id: run.id, run_attempt: run.run_attempt, head_sha: run.head_sha, tree_id: run.head_commit.tree_id,
      path: run.path, status: run.status, conclusion: run.conclusion,
      repository: run.repository.full_name, head_repository: run.head_repository.full_name},
    jobs: jobs.map(j => ({id: j.id, name: j.name, status: j.status, conclusion: j.conclusion})),
    artifact: {id: a.id, name: a.name, size_in_bytes: a.size_in_bytes, digest: a.digest, expired: a.expired,
      workflow_run: {id: a.workflow_run.id, head_sha: a.workflow_run.head_sha}}
  };
  fs.writeFileSync(path.join(root, 'producer-api.json'), JSON.stringify(metadata, null, 2) + '\n', {flag: 'wx'});
  core.info(`Bound producer ${run.id}, artifact ${a.id}, source ${run.head_sha}; immutable assets only; R2 binaries built from current source.`);
};
