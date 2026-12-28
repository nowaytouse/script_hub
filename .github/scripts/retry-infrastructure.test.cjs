'use strict';

const assert = require('node:assert/strict');
const test = require('node:test');
const retry = require('./retry-infrastructure.cjs');

const repo = { owner: 'example', repo: 'hub' };
const run = {
  name: 'Rust GUI', event: 'push', id: 7, workflow_id: 8, run_attempt: 1, conclusion: 'failure',
  head_branch: 'master', head_repository: { full_name: 'example/hub' },
};
const mac = { id: 11, run_attempt: 1, name: 'desktop (macos-latest)', conclusion: 'cancelled', runner_id: 0, steps: [] };
const record = { id: 12, run_attempt: 1, name: 'record / record', conclusion: 'failure',
  steps: [{ name: 'Run actions/checkout@abc', conclusion: 'failure' }] };
const capacity = 'The job was not acquired by Runner of type hosted even after multiple attempts';
const network = 'Failed to connect to github.com port 443 after 45 ms';

async function simulate({ event = run, jobs = [mac], message = capacity, latest = event } = {}) {
  const posts = [];
  const github = { async request(route, args) {
    if (route.endsWith('/jobs')) return { data: { total_count: jobs.length, jobs } };
    if (route.endsWith('/annotations')) return { data: [{ annotation_level: 'failure', message }] };
    if (route.endsWith('/runs')) return { data: { workflow_runs: [latest] } };
    assert.equal(route, 'POST /repos/{owner}/{repo}/actions/jobs/{job_id}/rerun');
    posts.push(args.job_id);
  } };
  await retry(github, repo, event, () => {});
  return posts;
}

test('retry only the unassigned desktop or disconnected receipt checkout', async () => {
  assert.deepEqual(await simulate({ jobs: [mac, { conclusion: 'success' }] }), [mac.id]);
  assert.deepEqual(await simulate({ event: { ...run, name: 'Publish GeoSite', event: 'schedule' },
    jobs: [record], message: network }), [record.id]);
});

test('two consecutive hosted allocation failures allow only one last desktop attempt', async () => {
  const event = { ...run, run_attempt: 2 };
  const second = { ...mac, id: 21, run_attempt: 2 };
  const jobs = [second, { conclusion: 'success' }, { conclusion: 'success' }];
  assert.deepEqual(await simulate({ event, jobs }), [second.id]);
  for (const input of [
    { latest: { ...event, run_attempt: 3 } },
    { latest: { ...event, id: 9 } },
    { jobs: [mac] },
    { jobs: [{ ...second, steps: [{ name: 'Tests', conclusion: 'failure' }] }] },
    { jobs: [{ ...second, runner_id: 42 }] },
    { jobs: [{ ...second, runner_id: undefined }] },
    { message: 'Cancelled manually' },
    { jobs: [{ ...record, run_attempt: 2 }], message: network },
    { event: { ...event, run_attempt: 3 }, jobs: [{ ...second, run_attempt: 3 }] },
  ]) assert.deepEqual(await simulate({ event, jobs, ...input }), []);
});

test('never retry untrusted, cancelled, stale or ambiguous work', async () => {
  for (const change of [{ event: 'pull_request' }, { head_repository: null }, { head_branch: 'topic' },
    { conclusion: 'cancelled' }, { run_attempt: 0 }, { run_attempt: undefined }]) {
    assert.deepEqual(await simulate({ event: { ...run, ...change } }), []);
  }
  for (const input of [{ latest: { ...run, id: 9 } }, { latest: { ...run, run_attempt: 2 } },
    { message: 'Cancelled manually' }, { jobs: [mac, record] }, { jobs: [{ ...mac, runner_id: 3 }] },
    { jobs: [record], message: 'Permission denied' }, { jobs: [{ ...record, name: 'publish' }], message: network },
    { jobs: [{ ...record, steps: [{ name: 'Tests', conclusion: 'failure' }] }], message: network }]) {
    assert.deepEqual(await simulate(input), []);
  }
});
