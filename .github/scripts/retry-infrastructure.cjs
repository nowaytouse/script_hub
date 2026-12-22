'use strict';

// Read only the default branch's code. Never check out or execute a failed run's artifacts.
module.exports = async function retry(github, repo, run, log) {
  if (run.conclusion !== 'failure' || run.head_branch !== 'master' ||
      run.head_repository?.full_name !== `${repo.owner}/${repo.repo}` ||
      !['push', 'schedule', 'workflow_dispatch'].includes(run.event) ||
      !['Rust GUI', 'Publish GeoSite'].includes(run.name)) return;

  const attempt = run.run_attempt;
  if (attempt !== 1 && !(run.name === 'Rust GUI' && attempt === 2)) {
    log(`Run ${run.id}: infrastructure retry limit reached (attempt ${attempt}).`);
    return;
  }

  const base = '/repos/{owner}/{repo}/actions';
  const { data } = await github.request(`GET ${base}/runs/{run_id}/jobs`, { ...repo, run_id: run.id });
  const failed = data.jobs.filter(job => !['success', 'skipped'].includes(job.conclusion));
  if (data.total_count !== data.jobs.length || failed.length !== 1) return;
  const [job] = failed;
  if (job.run_attempt !== attempt) return;

  const noRunner = run.name === 'Rust GUI' && /^desktop \((macos|windows)-latest\)$/.test(job.name) &&
    job.conclusion === 'cancelled' && job.runner_id === 0 && job.steps.length === 0;
  const checkout = attempt === 1 && job.name === 'record / record' && job.conclusion === 'failure' &&
    job.steps.some(step => step.conclusion === 'failure' && step.name.startsWith('Run actions/checkout@'));
  if (!noRunner && !checkout) return;

  const reason = noRunner ? /job was not acquired by Runner of type hosted/i
    : /Failed to connect to github\.com port 443|Could not resolve host: github\.com/i;
  const annotations = await github.request('GET /repos/{owner}/{repo}/check-runs/{check_run_id}/annotations',
    { ...repo, check_run_id: job.id });
  if (!annotations.data.some(a => a.annotation_level === 'failure' && reason.test(a.message))) return;

  // A stale retry could cancel the newer GUI build in the same concurrency group.
  const latest = await github.request(`GET ${base}/workflows/{workflow_id}/runs`,
    { ...repo, workflow_id: run.workflow_id, branch: run.head_branch, per_page: 1 });
  const [current] = latest.data.workflow_runs;
  if (current?.id !== run.id || current.run_attempt !== attempt || current.conclusion !== 'failure') {
    log(`Run ${run.id}: skipping superseded attempt ${attempt}.`);
    return;
  }
  await github.request(`POST ${base}/jobs/{job_id}/rerun`, { ...repo, job_id: job.id });
  log(`Run ${run.id}: requested attempt ${attempt + 1}/${noRunner ? 3 : 2} for job ${job.id} (${noRunner ? 'no hosted runner' : 'checkout outage'}).`);
};
