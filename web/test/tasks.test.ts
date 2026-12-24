import { strict as assert } from 'node:assert';
import { test } from 'node:test';
import { QueryClient } from '@tanstack/react-query';
import { ApiError } from '../src/api/client.ts';
import { execute, lookupRun, requestId, summary, uncertain, type Command } from '../src/tasks/api.ts';
import { changed, definition, edit, problem, stale, type Fields } from '../src/tasks/form.ts';
import { clearTaskHistory, historyQuery } from '../src/tasks/historyCache.ts';
import type { Definition, Run, Snapshot, Task } from '../src/tasks/types.ts';

const task: Task = {
  id: 1, name: '检查磁盘', user: 'pug-task', interpreter: 'bash', code: 'df -h', timeout: 10,
  plans: [{ kind: 'week', cron: '0 2 * * 1,2,3,4,5', enabled: true }],
  revision: '1-1-UTC', next: [3600, 7200, 10800], last: null, timezone: 'UTC',
};
const snapshot: Snapshot = { time: 120, timezone: 'UTC', users: ['pug-task'], tasks: [summary(task)] };

function scriptUser(settings: Definition | Fields) {
  assert.ok(!settings.action);
  return settings.user;
}

test('manual drafts respect account, name, timeout and UTF-8 byte limits', () => {
  const draft = edit(snapshot);
  assert.ok(!draft.fields.action);
  assert.deepEqual(draft.fields.plans, []);
  assert.equal(draft.fields.user, 'pug-task');
  assert.ok(!changed(draft));
  const valid = { ...draft.fields, name: ' 测试 ', code: 'a'.repeat(65_536) };
  assert.equal(problem(valid, snapshot.users), null);
  assert.equal(definition(valid).name, '测试');
  for (const patch of [
    { user: 'root' }, { name: 'x'.repeat(65) }, { name: 'x\t中' }, { code: '文'.repeat(22_000) },
    { code: '  ' }, { code: 'abc\0' }, { timeout: '' }, { timeout: '0.5' }, { timeout: '1441' },
  ]) assert.ok(problem({ ...valid, ...patch }, snapshot.users));
});

test('clearing the last schedule saves a manual task before an explicit run', async t => {
  const manual = { ...task, revision: '1-2-UTC', plans: [], next: [] };
  const fetch = t.mock.method(globalThis, 'fetch', async () => Response.json(manual));
  const draft = edit(snapshot, task);
  draft.fields = { ...draft.fields, plans: [] };
  assert.ok(changed(draft));
  assert.equal(problem(draft.fields, snapshot.users), null);
  const saved = await execute({ kind: 'save', draft, requestId: requestId() });
  assert.equal(saved.kind, 'save');
  assert.equal(fetch.mock.callCount(), 1);
  const [path, options] = fetch.mock.calls[0].arguments;
  assert.equal(path, '/api/tasks/1');
  assert.equal(options?.method, 'PUT');
  assert.deepEqual(JSON.parse(String(options?.body)).task.plans, []);

  await execute({ kind: 'run', task: saved.task, requestId: requestId() });
  assert.equal(fetch.mock.callCount(), 2);
  const [runPath, runOptions] = fetch.mock.calls[1].arguments;
  assert.equal(runPath, '/api/tasks/1/run');
  assert.equal(JSON.parse(String(runOptions?.body)).revision, manual.revision);
});

test('new tasks use the first available account, restored tasks keep their saved user', () => {
  const granted = { ...snapshot, users: ['root', 'backup', 'pug-task'] };
  const draft = edit(granted);
  assert.ok(!draft.fields.action);
  assert.equal(draft.fields.user, 'root');
  assert.equal(scriptUser(edit({ ...snapshot, users: ['backup', 'root', 'pug-task'] }).fields), 'backup');
  assert.equal(scriptUser(edit({ ...snapshot, users: [] }).fields), '');
  assert.equal(scriptUser(edit(granted, task).fields), 'pug-task');
  const fields = { ...draft.fields, name: task.name, code: task.code };
  assert.equal(problem(fields, granted.users), null);
  assert.equal(scriptUser(definition(fields)), 'root');

  const restored = edit(snapshot, { ...task, user: 'root' });
  assert.equal(scriptUser(restored.fields), 'root');
  assert.ok(problem(restored.fields, snapshot.users));
  assert.equal(problem(restored.fields, granted.users), null);
});

test('drafts retain the original revision and timezone across external edits and deletion', () => {
  const draft = edit(snapshot, task);
  assert.equal('code' in summary(task), false);
  assert.equal(changed(draft), false);
  const changedCode = { ...draft, fields: { ...draft.fields, code: 'df -i' } };
  assert.equal(changed(changedCode), true);
  assert.ok(!changedCode.base?.action);
  assert.equal(changedCode.base?.code, 'df -h');
  assert.equal(stale(changedCode, task, 'UTC'), false);
  assert.equal(stale(changedCode, { ...summary(task), revision: '2' }, 'UTC'), true);
  assert.equal(stale(changedCode, task, 'Asia/Shanghai'), true);
  assert.equal(stale(changedCode, undefined, 'UTC'), true);
  assert.equal(stale(edit(snapshot), undefined, 'UTC'), false);
});

test('creation retries keep the original request ID', async t => {
  const fetch = t.mock.method(globalThis, 'fetch', async () => Response.json(task));
  const draft = edit(snapshot);
  assert.ok(!draft.fields.action);
  draft.fields = { ...draft.fields, name: '手动任务', code: 'pwd' };
  const create: Command = { kind: 'save', draft, requestId: requestId() };
  fetch.mock.mockImplementationOnce(async () => { throw new TypeError('connection reset'); });
  await assert.rejects(execute(create), uncertain);
  assert.equal(fetch.mock.callCount(), 1);
  await execute(create);
  assert.equal(fetch.mock.callCount(), 2);
  for (const { arguments: [path, options] } of fetch.mock.calls) {
    assert.equal(path, '/api/tasks');
    assert.equal(options?.method, 'POST');
    assert.deepEqual(JSON.parse(String(options?.body)),
      { task: definition(draft.fields), timezone: 'UTC', requestId: create.requestId });
  }
});

test('lost manual responses can be checked repeatedly with read-only requests', async t => {
  const run: Command = { kind: 'run', task, requestId: requestId() };
  assert.match(run.requestId, /^[0-9a-f]{32}$/);
  const original = { id: 99, taskId: task.id, status: 'failed', exitCode: 7 };
  const fetch = t.mock.method(globalThis, 'fetch', async () => Response.json(original));
  fetch.mock.mockImplementationOnce(async () => { throw new TypeError('connection reset'); });
  await assert.rejects(execute(run), uncertain);
  assert.equal(fetch.mock.callCount(), 1);
  const [path, options] = fetch.mock.calls[0].arguments;
  assert.equal(path, '/api/tasks/1/run');
  assert.equal(options?.method, 'POST');
  assert.deepEqual(JSON.parse(String(options?.body)), { revision: task.revision, requestId: run.requestId });

  fetch.mock.mockImplementationOnce(async () => new Response(null, { status: 504 }));
  await assert.rejects(lookupRun(run), uncertain);
  fetch.mock.mockImplementationOnce(async () => new Response(null, { status: 404 }));
  assert.equal(await lookupRun(run), null);
  assert.deepEqual(await lookupRun(run), original);
  assert.equal(fetch.mock.callCount(), 4);
  for (const { arguments: [url, init] } of fetch.mock.calls.slice(1)) {
    assert.equal(url, `/api/tasks/1/run?requestId=${run.requestId}`);
    assert.equal(init?.method, 'GET');
    assert.equal(init?.body, undefined);
  }
});

test('ambiguous updates only accept a full match, including timezone and plan status', async t => {
  const fetch = t.mock.method(globalThis, 'fetch', async () => Response.json(task));
  const draft = edit(snapshot, task);
  assert.ok(!draft.fields.action);
  draft.fields = { ...draft.fields, code: 'pwd' };
  const save: Command = { kind: 'save', draft, requestId: requestId() };
  const saved = { ...task, code: 'pwd', revision: 'r2' };
  for (const current of [saved, task, { ...saved, timezone: 'Asia/Tokyo' }, { ...saved, plans: [] },
    { ...saved, plans: [{ ...task.plans[0], enabled: false }] }]) {
    fetch.mock.resetCalls();
    fetch.mock.mockImplementationOnce(async () => new Response(null, { status: 504 }));
    fetch.mock.mockImplementationOnce(async () => Response.json(current), 1);
    if (current === saved) assert.deepEqual(await execute(save), { kind: 'save', task: saved });
    else await assert.rejects(execute(save), ApiError);
    assert.deepEqual(fetch.mock.calls.map(c => c.arguments[1]?.method), ['PUT', 'GET']);
    assert.deepEqual(JSON.parse(String(fetch.mock.calls[0].arguments[1]?.body)),
      { task: definition(draft.fields), revision: task.revision, timezone: 'UTC' });
  }
});

test('deletion carries only the saved revision, including retries after an absent result', async t => {
  const fetch = t.mock.method(globalThis, 'fetch', async () => new Response(null, { status: 404 }));
  assert.deepEqual(await execute({ kind: 'delete', task }), { kind: 'delete', id: 1 });
  const [url, options] = fetch.mock.calls[0].arguments;
  assert.equal(url, '/api/tasks/1/delete');
  assert.deepEqual(JSON.parse(String(options?.body)), { revision: task.revision });
  assert.equal(uncertain(new ApiError(409, 'conflict')), false);
  assert.equal(uncertain(new DOMException('cancelled', 'AbortError')), false);
});

function result(taskId: number, id: number): Run {
  return {
    taskId, id, user: 'pug-task', name: '检查磁盘', trigger: 'scheduled',
    startedAt: 120, durationMs: 100, status: 'success', exitCode: 0,
  };
}

test('history requests follow the selected task and keep older pages stable as runs arrive', async t => {
  const fetch = t.mock.method(globalThis, 'fetch', async () => Response.json([]));
  const client = new QueryClient();
  t.after(() => client.clear());
  const first = historyQuery(3, undefined, [result(3, 42)]);
  const older = historyQuery(3, 23, [result(3, 42)]);
  for (const query of [historyQuery(), first, older, historyQuery(4)]) {
    await client.fetchQuery(query);
  }
  assert.deepEqual(fetch.mock.calls.map(call => call.arguments[0]), [
    '/api/tasks/runs', '/api/tasks/runs?taskId=3&limit=21',
    '/api/tasks/runs?taskId=3&limit=21&before=23', '/api/tasks/runs?taskId=4&limit=21',
  ]);
  assert.ok(fetch.mock.calls.every(call => call.arguments[1]?.method === 'GET'));
  assert.notDeepEqual(historyQuery(3, undefined, [result(3, 43)]).queryKey, first.queryKey);
  assert.deepEqual(historyQuery(3, 23, [result(3, 43)]).queryKey, older.queryKey);
});

test('the first page keeps polling when skips push an active run out of view', t => {
  const client = new QueryClient();
  t.after(() => client.clear());
  const active: Run = { ...result(3, 1), status: 'running', durationMs: null, exitCode: null };
  const interval = (before?: number) => {
    const options = historyQuery(3, before, [active]);
    const query = client.getQueryCache().build(client, { ...options, queryKey: [...options.queryKey] });
    query.setData([{ ...result(3, 42), status: 'skipped' }]);
    assert.ok(typeof options.refetchInterval === 'function');
    return options.refetchInterval(query);
  };
  assert.equal(interval(), 2000);
  assert.equal(interval(43), false);
});

test('deletion clears the task history and its output before the overview reloads', () => {
  const client = new QueryClient();
  const removed = result(1, 41);
  const kept = result(2, 42);
  const overview = historyQuery().queryKey;
  client.setQueryData(overview, [kept, removed]);
  for (const run of [removed, kept]) {
    client.setQueryData(historyQuery(run.taskId, 45).queryKey, [run]);
    client.setQueryData(['task-output', run.id], { ...run, output: 'log' });
  }
  clearTaskHistory(client, 1);
  assert.deepEqual(client.getQueryData(overview), [kept]);
  assert.ok(client.getQueryState(overview)?.isInvalidated);
  assert.deepEqual(client.getQueryData(historyQuery(1, 45).queryKey), []);
  assert.equal(client.getQueryData(['task-output', 41]), undefined);
  assert.deepEqual(client.getQueryData(historyQuery(2, 45).queryKey), [kept]);
  assert.deepEqual(client.getQueryData(['task-output', 42]), { ...kept, output: 'log' });
  client.clear();
});
