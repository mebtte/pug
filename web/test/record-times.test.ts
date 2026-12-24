import { strict as assert } from 'node:assert';
import { test } from 'node:test';
import { MantineProvider, Modal } from '@mantine/core';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { MemoryRouter } from 'react-router';
import { createServer } from 'vite';
import { defaults } from '../src/logs/api.ts';

test('logs and Wi-Fi records show the same target host time across midnight', async t => {
  const vite = await createServer({
    server: { middlewareMode: true, ws: false, watch: null },
    optimizeDeps: { noDiscovery: true },
    cacheDir: 'node_modules/.vite-record-test',
    logLevel: 'silent',
  });
  t.after(() => vite.close());
  const { default: Logs } = await vite.ssrLoadModule('/src/logs/Logs.tsx');
  const { default: Network } = await vite.ssrLoadModule('/src/network/Network.tsx');
  const client = new QueryClient();
  t.after(() => client.clear());
  // Render the connection history inside the page for this static check.
  const theme = { components: { Modal: Modal.extend({ defaultProps: { withinPortal: false, keepMounted: true } }) } };
  function render(path: string) {
    const page = createElement(path === '/network' ? Network : Logs);
    const router = createElement(MemoryRouter, { initialEntries: [path] }, page);
    return renderToStaticMarkup(createElement(MantineProvider, { env: 'test', theme },
      createElement(QueryClientProvider, { client }, router)));
  }

  const time = Date.parse('2026-03-01T19:00:02Z') / 1000;
  const timezone = 'Asia/Shanghai';
  const name = 'wlan0';
  client.setQueryData(['logs', 1, defaults], { timezone, total: 1, pageSize: 20,
    records: [{ id: 1, time, category: 'network', result: 'success', action: '连接', actor: 'admin' }] });
  client.setQueryData(['reboot-history'], { timezone, time, uptime: 0, records: [{ kind: 'boot', time }] });
  const interfaces = [{ name, kind: 'wifi', gateways: [], addresses: [], rxRate: 0, txRate: 0 }];
  client.setQueryData(['network'], { timezone, dns: [], interfaces });
  client.setQueryData(['network', 'wifi', [name]], [{
    name, enabled: true, backend: 'networkManager', saved: [],
    reconnect: { enabled: true, minutes: 5, lastCheck: time, lastAttempt: time + 1 },
  }]);
  client.setQueryData(['network', 'history', '', 1], { names: [name], total: 1,
    items: [{ id: 1, name, time, ssid: 'Office', event: 'connected' }] });

  function checkPage(path: string, label: string) {
    const html = render(path);
    assert.ok(html.includes(label), path);
    assert.ok(html.includes('>2026-03-02 03:00:02<'), path);
    assert.doesNotMatch(html, /主机时区|本地时间|Asia\/Shanghai/);
    return html;
  }
  checkPage('/logs', '保留 90 天');
  checkPage('/logs?tab=power', '最近 30 个事件');
  const network = checkPage('/network', '最近 30 天');
  assert.ok(network.includes('上次检查 2026-03-02 03:00:02'));
  assert.ok(network.includes('上次重连 2026-03-02 03:00:03'));

  client.setQueryData(['network'], { timezone: 'UTC', dns: [], interfaces });
  assert.ok(render('/network').includes('上次重连 2026-03-01 19:00:03'));
  // With the adapter removed, the same records follow the latest host setting.
  client.setQueryData(['network'], { timezone: 'UTC', dns: [], interfaces: [] });
  assert.ok(render('/network').includes('>2026-03-01 19:00:02<'));
});
