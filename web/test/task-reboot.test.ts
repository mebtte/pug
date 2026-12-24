import { strict as assert } from 'node:assert';
import { test } from 'node:test';
import { ApiError } from '../src/api/client.ts';
import { execute, lookupRun, requestId, summary, uncertain, type Command } from '../src/tasks/api.ts';
import { changed, definition, edit, problem, sameTask, stale } from '../src/tasks/form.ts';
import { describe } from '../src/tasks/plans.ts';
import type { Snapshot, Task } from '../src/tasks/types.ts';

const saved: Task = {
  id: 4, name: '每周维护', action: 'reboot', revision: 'task-2-UTC', timezone: 'UTC', last: null, next: [],
  plans: [
    { kind: 'week', cron: '5 3 * * 1,3,0', enabled: true },
    { kind: 'daily', cron: '0 4 * * *', enabled: false },
  ],
};
const snapshot: Snapshot = { time: 120, timezone: 'UTC', users: [], tasks: [summary(saved)] };

test('reboot presets start paused at 04:00 and need only a name and plans', async t => {
  const draft = edit(snapshot, 'reboot');
  assert.equal(changed(draft), false);
  assert.equal(problem(draft.fields, []), null);
  assert.ok(problem({ ...draft.fields, name: ' ' }, ['root']));
  const preset = { action: 'reboot', name: '重启主机', plans: [{ kind: 'daily', cron: '0 4 * * *', enabled: false }] };
  assert.deepEqual(definition(draft.fields), preset);
  assert.deepEqual(definition(edit({ ...snapshot, users: ['root'] }, 'reboot').fields), preset);

  const create: Command = { kind: 'save', draft, requestId: requestId() };
  const fetch = t.mock.method(globalThis, 'fetch', async () => Response.json({ ...saved, ...preset }));
  await execute(create);
  const [path, init] = fetch.mock.calls[0].arguments;
  assert.equal(path, '/api/tasks');
  assert.equal(init?.method, 'POST');
  assert.deepEqual(JSON.parse(String(init?.body)), { task: preset, timezone: 'UTC', requestId: create.requestId });
});

test('restored reboot tasks retain weekdays, paused schedules, and manual-only mode', () => {
  const draft = edit(snapshot, saved);
  assert.equal(summary(saved).action, 'reboot');
  assert.equal(describe(saved.plans[0]), '周一 周三 周日 03:05');
  assert.equal(sameTask(definition(draft.fields), saved), true);
  assert.equal(changed(draft), false);
  assert.equal(stale(draft, summary(saved), 'Asia/Shanghai'), true);
  assert.equal(stale(draft, { ...summary(saved), revision: 'task-3-UTC' }, 'UTC'), true);
  assert.equal(stale(draft, undefined, 'UTC'), true);
  const manual = { ...saved, plans: [] };
  const fields = edit(snapshot, manual).fields;
  assert.deepEqual(fields.plans, []);
  assert.deepEqual(definition(fields), { name: saved.name, action: saved.action, plans: [] });
  assert.ok(changed({ ...draft, fields }));
  assert.equal(sameTask(manual, { name: manual.name, plans: [], user: 'root', code: 'pwd', interpreter: 'sh', timeout: 1 }), false);
});

test('lost update replies require the same action, plan state, and timezone', async t => {
  const draft = edit(snapshot, saved);
  draft.fields = { ...draft.fields, name: '周末维护', plans: draft.fields.plans.map(plan => ({ ...plan, enabled: false })) };
  const command: Command = { kind: 'save', draft, requestId: requestId() };
  const updated = { ...saved, ...definition(draft.fields), revision: 'task-3-UTC' };
  const fetch = t.mock.method(globalThis, 'fetch', async () => new Response(null, { status: 409 }));
  for (const current of [updated, { ...updated, plans: saved.plans }, { ...updated, timezone: 'Asia/Shanghai' },
    { ...updated, action: undefined, user: 'pug-task', code: 'pwd', interpreter: 'sh', timeout: 1 }]) {
    fetch.mock.resetCalls();
    fetch.mock.mockImplementationOnce(async () => Response.json(current), 1);
    if (current === updated) assert.deepEqual(await execute(command), { kind: 'save', task: updated });
    else await assert.rejects(execute(command), ApiError);
    assert.deepEqual(fetch.mock.calls.map(call => call.arguments[1]?.method), ['PUT', 'GET']);
    assert.deepEqual(JSON.parse(String(fetch.mock.calls[0].arguments[1]?.body)),
      { task: definition(draft.fields), revision: saved.revision, timezone: 'UTC' });
  }
});

test('manual reboot binds explicit confirmation to one task revision and checks lost replies by request ID', async t => {
  const run: Command = { kind: 'run', task: summary(saved), requestId: requestId() };
  const original = { id: 11, taskId: saved.id, status: 'success', user: '', exitCode: null };
  const fetch = t.mock.method(globalThis, 'fetch', async () => Response.json(original));
  fetch.mock.mockImplementationOnce(async () => { throw new TypeError('disconnected'); });
  await assert.rejects(execute(run), uncertain);
  assert.deepEqual(await lookupRun(run), original);
  assert.equal(fetch.mock.callCount(), 2);
  const [[path, init], [lookup, query]] = fetch.mock.calls.map(call => call.arguments);
  assert.equal(path, '/api/tasks/4/reboot');
  assert.equal(init?.method, 'POST');
  assert.deepEqual(JSON.parse(String(init?.body)), { revision: saved.revision, requestId: run.requestId, confirm: true });
  assert.equal(lookup, '/api/tasks/4/run?requestId=' + run.requestId);
  assert.equal(query?.method, 'GET');
});
