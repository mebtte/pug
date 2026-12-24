import { strict as assert } from 'node:assert';
import { test } from 'node:test';
import { defaults, readLogs, readPowerHistory, type LogPage } from '../src/logs/api.ts';

test('the power tab reads current host events independently of the audit filter and page', async t => {
  const first = { time: 3600, uptime: 600, timezone: 'UTC', records: [{ kind: 'boot', time: 3000 }] };
  const target = { time: 7200, uptime: 120, timezone: 'Asia/Shanghai', records: [{ kind: 'boot', time: 7080 }] };
  const fetch = t.mock.method(globalThis, 'fetch', async () => Response.json(target));
  fetch.mock.mockImplementationOnce(async () => Response.json(first));
  assert.deepEqual(await readPowerHistory(), first);
  assert.deepEqual(await readPowerHistory(), target);
  assert.equal(fetch.mock.callCount(), 2);
  for (const { arguments: [url, options] } of fetch.mock.calls) {
    assert.equal(url, '/api/reboot/history');
    assert.equal(options?.method, 'GET');
  }
});

test('logs start with all categories and outcomes for the full retention period', async t => {
  const page = { page: 1, pageSize: 20, total: 0, records: [], timezone: 'Asia/Shanghai' };
  const fetch = t.mock.method(globalThis, 'fetch', async () => Response.json(page));
  assert.equal(defaults.days, '90');
  assert.deepEqual(await readLogs(1, { ...defaults, q: '   ' }), page);
  const [url, options] = fetch.mock.calls[0].arguments;
  assert.equal(url, '/api/logs?page=1');
  assert.equal(options?.method, 'GET');
});

test('a filtered page keeps the full search term and server timezone, actor and source IP', async t => {
  const page: LogPage = {
    page: 2, pageSize: 20, total: 21, timezone: 'UTC',
    records: [{
      id: 42, time: 1800000000, category: 'tasks', result: 'failure',
      action: '运行任务', detail: '备份 #3 & + 50%', actor: 'admin', ip: '2001:db8::1',
    }],
  };
  const fetch = t.mock.method(globalThis, 'fetch', async () => Response.json(page));
  const q = '备份 #3 & + 50%';
  const filters = { category: 'tasks', result: 'failure', days: '7', q: ` ${q}  ` };
  assert.deepEqual(await readLogs(2, filters), page);
  const url = new URL(String(fetch.mock.calls[0].arguments[0]), 'http://localhost');
  assert.equal(url.pathname, '/api/logs');
  assert.equal(url.hash, '');
  assert.deepEqual(Object.fromEntries(url.searchParams), { page: '2', ...filters, q });
});
