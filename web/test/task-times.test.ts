import { strict as assert } from 'node:assert';
import { test } from 'node:test';
import { MantineProvider } from '@mantine/core';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { createServer } from 'vite';
import { summary } from '../src/tasks/api.ts';
import { edit } from '../src/tasks/form.ts';
import type { Snapshot, Task } from '../src/tasks/types.ts';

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
  client.setQueryData(['task-runs', undefined], []);
  const render = (original: Task) => renderToStaticMarkup(createElement(MantineProvider, null,
    createElement(QueryClientProvider, { client },
      createElement(TaskList, { snapshot }),
      createElement(Editor, { snapshot, draft: edit(snapshot, original) }),
      createElement(History, { timezone }),
    )));
  const html = render(task);
  assert.ok(html.includes('2026-03-02 03:00'));
  assert.equal(html.match(/>03:00</g)?.length, 3);
  assert.ok(html.includes('暂无运行记录'));
  assert.ok(!html.includes('主机时间') && !html.includes(timezone));

  const earlier = { ...task, revision: 'r0' };
  assert.ok(!render(earlier).includes(timezone));
  assert.ok(render({ ...earlier, timezone: 'UTC' }).includes(`请按新时区 ${timezone} 核对计划`));
});
