import { strict as assert } from 'node:assert';
import { test } from 'node:test';
import { ApiError } from '../src/api/client.ts';
import { execute, requestId, summary, type Command } from '../src/tasks/api.ts';
import { browseFrom, readDirectories } from '../src/tasks/backup/directory.ts';
import { archiveName, archiveSuffix, filenameStem } from '../src/tasks/backup/filename.ts';
import { changed, definition, edit, problem, sameTask, stale } from '../src/tasks/form.ts';
import type { Snapshot, Task } from '../src/tasks/types.ts';

const saved: Task = {
  name: '每日备份', action: 'backup', directory: '/mnt/备份 1',
  id: 5, revision: 'task-2-UTC', timezone: 'UTC', last: null, next: [],
  plans: [
    { kind: 'daily', cron: '15 2 * * *', enabled: true },
    { kind: 'week', cron: '0 4 * * 0', enabled: false },
  ],
};
const snapshot: Snapshot = { time: 120, timezone: 'UTC', users: [], tasks: [summary(saved)] };

test('backup presets start paused and require a host directory instead of a script', async t => {
  const draft = edit({ ...snapshot, users: ['root'] }, 'backup');
  assert.equal(changed(draft), false);
  assert.equal(draft.fields.action, 'backup');
  for (const directory of ['', 'relative/path', '~/backup', '/tmp/../backup', '/mnt/bad\nname', '/' + '备'.repeat(1365)]) {
    assert.ok(problem({ ...draft.fields, directory }, []));
    assert.equal(browseFrom(directory), '/');
  }
  const directory = '/mnt//./备份 1/';
  assert.equal(browseFrom(directory), saved.directory);
  draft.fields = { ...draft.fields, directory };
  assert.equal(problem(draft.fields, []), null);
  assert.ok(problem({ ...draft.fields, name: ' ' }, []));
  assert.ok(changed(draft));
  const task = { name: '备份 Pug', action: 'backup', directory, plans: [{ kind: 'daily', cron: '0 3 * * *', enabled: false }] };
  const create: Command = { kind: 'save', draft, requestId: requestId() };
  const fetch = t.mock.method(globalThis, 'fetch', async () => Response.json({ ...saved, ...task }));
  await execute(create);
  const [path, init] = fetch.mock.calls[0].arguments;
  assert.equal(path, '/api/tasks');
  assert.equal(init?.method, 'POST');
  assert.deepEqual(JSON.parse(String(init?.body)), { task, timezone: 'UTC', requestId: create.requestId });
});

test('directory browsing keeps host paths in POST data and discards cancelled results', async t => {
  const controller = new AbortController();
  const root = { path: '/', directories: ['mnt', 'var'], selectable: false, truncated: true };
  const empty = { path: '/mnt/backups #1', directories: [], selectable: true, truncated: false };
  const fetch = t.mock.method(globalThis, 'fetch', async () => Response.json(empty));
  fetch.mock.mockImplementationOnce(async () => Response.json(root));
  for (const listing of [root, empty]) {
    assert.deepEqual(await readDirectories(listing.path, controller.signal), listing);
    const [path, init] = fetch.mock.calls.at(-1)!.arguments;
    assert.equal(path, '/api/tasks/backup-directories');
    assert.equal(init?.method, 'POST');
    assert.deepEqual(JSON.parse(String(init?.body)), { path: listing.path });
  }
  fetch.mock.mockImplementationOnce(async () => new Response(null, { status: 404 }));
  await assert.rejects(readDirectories('/missing', controller.signal), ApiError);
  const pending = readDirectories(empty.path, controller.signal);
  controller.abort();
  await assert.rejects(pending, { name: 'AbortError' });
});

test('restoring a backup retains its exact directory, enabled and paused schedules, and manual-only mode', () => {
  for (const plans of [saved.plans, []]) {
    const task: Task = { ...saved, plans };
    const draft = edit(snapshot, task);
    assert.deepEqual(definition(draft.fields), { name: task.name, action: 'backup', directory: task.directory, plans });
    assert.equal(changed(draft), false);
    assert.equal(stale(draft, undefined, snapshot.timezone), true);
    assert.equal(sameTask(task, { name: task.name, action: 'reboot', plans }), false);
  }
});

test('a lost edit response requires a readback with the same backup directory', async t => {
  const draft = edit(snapshot, saved);
  assert.equal(draft.fields.action, 'backup');
  const directory = '/srv/new';
  draft.fields = { ...draft.fields, directory };
  assert.ok(changed(draft));
  const command: Command = { kind: 'save', draft, requestId: requestId() };
  const updated = { ...saved, directory, revision: 'task-3-UTC' };
  const fetch = t.mock.method(globalThis, 'fetch', async () => new Response(null, { status: 409 }));
  fetch.mock.mockImplementationOnce(async () => Response.json(saved), 1);
  await assert.rejects(execute(command), ApiError);
  fetch.mock.mockImplementationOnce(async () => Response.json(updated), 3);
  assert.deepEqual(await execute(command), { kind: 'save', task: updated });
  assert.deepEqual(fetch.mock.calls.map(call => call.arguments[1]?.method), ['PUT', 'GET', 'PUT', 'GET']);
  assert.deepEqual(JSON.parse(String(fetch.mock.calls[0].arguments[1]?.body)),
    { task: definition(draft.fields), revision: saved.revision, timezone: 'UTC' });
});

test('manual backup and deletion operate on the saved revision', async t => {
  const task = summary(saved);
  assert.equal(task.action, 'backup');
  assert.equal(task.directory, saved.directory);
  const run = { taskId: task.id, action: task.action, status: 'success', output: '/mnt/备份 1/pug-example.tar.gz' };
  const fetch = t.mock.method(globalThis, 'fetch', async () => Response.json(run));
  const id = requestId();
  assert.deepEqual(await execute({ kind: 'run', task, requestId: id }), { kind: 'run', run });
  assert.deepEqual(await execute({ kind: 'delete', task }), { kind: 'delete', id: task.id });
  const [[path, init], [remove, options]] = fetch.mock.calls.map(call => call.arguments);
  assert.equal(path, '/api/tasks/5/run');
  assert.equal(init?.method, 'POST');
  assert.deepEqual(JSON.parse(String(init?.body)), { revision: task.revision, requestId: id });
  assert.equal(remove, '/api/tasks/5/delete');
  assert.deepEqual(JSON.parse(String(options?.body)), { revision: task.revision });
});

test('a backup filename is optional and normalizes to one .tar.gz suffix', () => {
  const draft = edit(snapshot, saved);
  assert.equal(draft.fields.action, 'backup');
  const withName = (filename: string) => ({ ...draft.fields, filename });
  for (const filename of ['../pug', '/etc/pug', 'sub/name', 'sub\\name', ' ', '.tar.gz', 'a\nb', '..', '.', 'a'.repeat(249)]) {
    assert.ok(problem(withName(filename), []), filename);
  }
  assert.equal(problem(withName('a'.repeat(248)), []), null);
  assert.deepEqual(definition(withName('')), definition(draft.fields));
  const fields = withName('每晚 备份');
  assert.equal(problem(fields, []), null);
  assert.ok(changed({ ...draft, fields }));
  const named = definition(fields);
  assert.equal(named.action, 'backup');
  assert.equal(named.filename, '每晚 备份.tar.gz');
  assert.deepEqual(named, definition(withName('每晚 备份.tar.gz')));
  assert.ok(!sameTask(named, definition(withName('其他'))));
  const restored = edit(snapshot, { ...saved, ...named });
  assert.deepEqual(definition(restored.fields), named);
  assert.ok(!changed(restored));
  assert.ok(changed({ ...restored, fields: withName('') }));
});

test('the fixed suffix stays outside the editable name after pasting and restoring', () => {
  assert.equal(archiveSuffix, '.tar.gz');
  assert.equal(filenameStem(), '');
  assert.equal(archiveName(filenameStem('')), '');
  for (const raw of ['每日 备份', 'pug.v2', '2026.12.24']) {
    const full = raw + archiveSuffix;
    assert.equal(filenameStem(raw), raw);
    assert.equal(filenameStem(full), raw);
    assert.equal(archiveName(filenameStem(full)), full);
    const restored = edit(snapshot, { ...saved, action: 'backup', directory: '/srv', filename: full });
    assert.equal(restored.fields.action, 'backup');
    assert.equal(filenameStem(restored.fields.filename), raw);
    assert.equal(changed(restored), false);
  }
});
