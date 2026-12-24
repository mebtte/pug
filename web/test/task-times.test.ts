import { strict as assert } from 'node:assert';
import { test } from 'node:test';
import { MantineProvider } from '@mantine/core';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { createServer } from 'vite';
import { summary } from '../src/tasks/api.ts';
import { edit } from '../src/tasks/form.ts';
import { historyQuery } from '../src/tasks/historyCache.ts';
import { taskOrderPreference, taskRows, type TaskOrder } from '../src/tasks/rows.ts';
import type { Plan, Run, Snapshot, Summary, Task } from '../src/tasks/types.ts';

test('the browser restores task order separately for each installation and defaults on invalid values', () => {
  const preference = taskOrderPreference('/pug/');
  assert.notEqual(preference.key, taskOrderPreference('/').key);
  assert.equal(preference.defaultValue, 'none');
  assert.equal(preference.getInitialValueInEffect, false);
  for (const order of ['ascending', 'descending', 'none'] as const) {
    assert.equal(preference.deserialize(preference.serialize(order)), order);
  }
  for (const value of [undefined, '', 'invalid', 'constructor']) {
    assert.equal(preference.deserialize(value), 'none');
  }
});

test('restored tasks sort by the target host clock, keeping ties and manual tasks in list order', () => {
  const at = (time: string) => Date.parse(time + '+08:00') / 1000;
  const plan = (cron: string, enabled = true): Plan => ({ kind: 'cron', cron, enabled });
  const task = (id: number, plans: Plan[], ...next: string[]): Summary => ({
    id, name: String(id), action: 'reboot', revision: 'r1', last: null, plans, next: next.map(at),
  });
  const snapshot: Snapshot = {
    timezone: 'Asia/Shanghai', time: at('2026-03-01T17:00'), users: [],
    tasks: [
      task(6, []),
      task(5, [plan('5 3 * * 2')], '2026-03-03T03:05'),
      task(4, [plan('0 0 * * *'), plan('0 18 * * *')], '2026-03-01T18:00', '2026-03-02T00:00'),
      task(3, [plan('0 1 * * *', false)]),
      task(2, [plan('5 3 * * *')], '2026-03-02T03:05'),
      task(1, [plan('0 3 * * *')], '2026-03-02T03:00'),
    ],
  };
  const ids = (order: TaskOrder) => taskRows(snapshot, order).map(row => row.task.id);
  assert.deepEqual(ids('ascending'), [1, 5, 2, 4, 6, 3]);
  assert.deepEqual(ids('descending'), [4, 5, 2, 1, 6, 3]);
  assert.deepEqual(ids('none'), [6, 5, 4, 3, 2, 1]);
});

test('restored tasks show run times in the target zone without a clock or zone labels', async t => {
  const vite = await createServer({
    server: { middlewareMode: true, ws: false, watch: null },
    optimizeDeps: { noDiscovery: true },
    cacheDir: 'node_modules/.vite-task-test',
    logLevel: 'silent',
  });
  t.after(() => vite.close());
  const { TaskList } = await vite.ssrLoadModule('/src/tasks/TaskList.tsx');
  const { Editor } = await vite.ssrLoadModule('/src/tasks/Editor.tsx');
  const { History } = await vite.ssrLoadModule('/src/tasks/History.tsx');
  const client = new QueryClient();
  t.after(() => client.clear());

  // The target's 03:00 run falls on the previous UTC date.
  const timezone = 'Asia/Shanghai';
  const first = Date.parse('2026-03-01T19:00:00Z') / 1000;
  const task: Task = {
    id: 1, action: 'reboot', name: '每日重启', revision: 'r1', timezone, last: null,
    plans: [{ kind: 'daily', cron: '0 3 * * *', enabled: true }],
    next: [first, first + 86400, first + 172800],
  };
  const snapshot: Snapshot = { timezone, time: first - 60, tasks: [summary(task)], users: [] };
  client.setQueryData(historyQuery().queryKey, []);
  const render = (original: Task, order: TaskOrder = 'none') => renderToStaticMarkup(createElement(MantineProvider, null,
    createElement(QueryClientProvider, { client },
      createElement(TaskList, { snapshot, order }),
      createElement(Editor, { snapshot, draft: edit(snapshot, original) }),
      createElement(History, { timezone }),
    )));
  const html = render(task);
  assert.ok(html.includes('aria-label="任务排序"'));
  assert.match(html, /<th aria-sort="none"><button [^>]*title="[^"]*升序[^"]*">运行计划</);
  assert.match(render(task, 'ascending'), /<th aria-sort="ascending"><button [^>]*title="[^"]*降序[^"]*">运行计划</);
  assert.match(render(task, 'descending'), /<th aria-sort="descending"><button [^>]*title="恢复默认排序">运行计划</);
  assert.ok(html.includes('2026-03-02 03:00'));
  assert.equal(html.match(/>03:00</g)?.length, 3);
  assert.ok(html.includes('暂无运行记录'));
  assert.match(html, /<button [^>]*aria-label="运行日志 每日重启"[^>]*aria-haspopup="dialog"[^>]*><span [^>]*><svg/);
  assert.ok(html.includes('保留 90 天'));
  assert.ok(!html.includes('主机时间') && !html.includes(timezone));

  const rows = Array.from({ length: 21 }, (_, i): Run => ({
    id: 42 - i, taskId: task.id, name: task.name, user: '', action: 'reboot', trigger: 'scheduled',
    startedAt: first - i * 60, durationMs: 120, exitCode: null, status: 'success',
  }));
  client.setQueryData(historyQuery(task.id).queryKey, rows);
  const dialog = renderToStaticMarkup(createElement(MantineProvider, null,
    createElement(QueryClientProvider, { client },
      createElement(History, { timezone, taskId: task.id, inDialog: true }),
    )));
  assert.ok(dialog.includes('aria-label="运行日志"'));
  assert.ok(dialog.includes('保留 90 天') && dialog.includes('下一页'));
  assert.equal(dialog.match(/data-label="开始时间"/g)?.length, 20);
  assert.ok(dialog.includes('2026-03-02 03:00'));
  assert.ok(!dialog.includes('2026-03-02 02:40'));

  const earlier = { ...task, revision: 'r0' };
  assert.ok(!render(earlier).includes(timezone));
  assert.ok(render({ ...earlier, timezone: 'UTC' }).includes(`请按新时区 ${timezone} 核对计划`));
});
