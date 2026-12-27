// One failed 9cda Portable, consumed unchanged for diagnostic observation only.
module.exports = async ({github, context, core}) => {
  const repository = 'joker1228550/Pianino-Autoplay';
  const product = '9cda276a6ad8eef7e6799a9f121d89bab850c05d';
  const tree = '3e2583e85ebd4f9c61f29d88270c19100ad5f0d6';
  const producer = 52035672710, attempt = 1, jobId = 160893432348, artifactId = 17946089415;
  const expectedBytes = 101485772;
  const expectedHash = '0209713aea0d379c6f7e01b7c6017e46447a8efc4461f786f90cb99b8f44b1dc';
  const {owner, repo} = context.repo;
  if (`${owner}/${repo}` !== repository) throw new Error('Wrong phase diagnostic repository');
  const {data: run} = await github.request('GET /repos/{owner}/{repo}/actions/runs/{run_id}/attempts/{attempt_number}', {
    owner, repo, run_id: producer, attempt_number: attempt
  });
  const {data: artifact} = await github.rest.actions.getArtifact({owner, repo, artifact_id: artifactId});
  const {data: job} = await github.rest.actions.getJobForWorkflowRun({owner, repo, job_id: jobId});
  if (run.id !== producer || run.run_attempt !== attempt || run.head_sha !== product ||
      run.head_commit?.tree_id !== tree || run.path !== '.github/workflows/pianino-c9.yml' ||
      run.status !== 'completed' || run.conclusion !== 'failure' ||
      run.repository?.full_name !== repository || run.head_repository?.full_name !== repository ||
      job.id !== jobId || job.run_id !== producer || job.run_attempt !== attempt || job.head_sha !== product ||
      job.name !== 'native-portable' || job.status !== 'completed' || job.conclusion !== 'failure') {
    throw new Error('Exact original failed producer/job differs');
  }
  if (artifact.id !== artifactId || artifact.name !== `pianino-c9-portable-${product}-${producer}-${attempt}` ||
      artifact.expired !== false || artifact.size_in_bytes !== expectedBytes ||
      artifact.digest !== `sha256:${expectedHash}` || artifact.workflow_run?.id !== producer ||
      artifact.workflow_run?.head_sha !== product) {
    throw new Error('Exact retained failed Portable artifact differs');
  }
  const response = await github.rest.actions.downloadArtifact({owner, repo, artifact_id: artifactId, archive_format: 'zip'});
  const fs = require('fs'), path = require('path'), crypto = require('crypto');
  const bytes = Buffer.from(response.data);
  if (bytes.length !== expectedBytes || crypto.createHash('sha256').update(bytes).digest('hex') !== expectedHash) {
    throw new Error('Downloaded original artifact bytes changed');
  }
  const root = path.join(process.env.RUNNER_TEMP, 'journal-phase-source');
  fs.mkdirSync(root);
  fs.mkdirSync(path.join(root, 'api'));
  fs.writeFileSync(path.join(root, 'producer-artifact.zip'), bytes, {flag: 'wx'});
  for (const [name, value] of Object.entries({run, artifact, job})) {
    fs.writeFileSync(path.join(root, 'api', `${name}.json`), JSON.stringify(value, null, 2) + '\n', {flag: 'wx'});
  }
  core.info(`Retained failed Portable ${artifactId} / ${product}; diagnostic only, no product build.`);
};
