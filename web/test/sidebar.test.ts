import { strict as assert } from 'node:assert';
import { test } from 'node:test';
import { MantineProvider } from '@mantine/core';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { createElement, type MouseEvent } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { MemoryRouter } from 'react-router';
import { createServer } from 'vite';
import { loginDestination, pages, sidebarPreference } from '../src/app/sidebar.ts';
import { intercept, type NavigationGuard } from '../src/app/navigation.ts';

test('the icon rail and full drawer share all labelled links in order', () => {
  assert.deepEqual(pages.map(({ to, label }) => [to, label]), [
    ['/', '状态'], ['/network', '网络'], ['/tasks', '定时任务'],
    ['/logs', '日志'], ['/system', '系统'], ['/settings', '设置'],
  ]);
  assert.equal(new Set(pages.map(({ icon }) => icon)).size, pages.length);
});

test('a restored session shows a labelled logout button below the links without account details', async t => {
  const vite = await createServer({
    server: { middlewareMode: true, ws: false, watch: null },
    optimizeDeps: { noDiscovery: true },
    cacheDir: 'node_modules/.vite-sidebar-test',
    logLevel: 'silent',
  });
  t.after(() => vite.close());
  const { App } = await vite.ssrLoadModule('/src/app/App.tsx');
  const client = new QueryClient();
  t.after(() => client.clear());
  client.setQueryData(['session'], { username: 'restored-admin' });
  const router = createElement(MemoryRouter, null, createElement(App));
  const html = renderToStaticMarkup(createElement(MantineProvider, { env: 'test' },
    createElement(QueryClientProvider, { client }, router)));
  const sidebar = html.match(/<aside\b.*?<\/aside>/s)?.[0];
  assert.ok(sidebar);
  assert.match(sidebar, /aria-label="日志".*aria-label="系统"/s);
  assert.doesNotMatch(sidebar, /restored-admin|lucide-user-round/);
  assert.match(sidebar, /<\/nav>.*<button[^>]*aria-label="退出登录"[^>]*>.*<\/svg>退出登录<\/button>/s);
});

test('sign-in restores the power log tab and limits return paths to recognized pages', () => {
  assert.equal(loginDestination('/logs?tab=power'), '/logs?tab=power');
  assert.equal(loginDestination('/logs?x=1&tab=power'), '/logs?tab=power');
  assert.equal(loginDestination('/logs?tab=unknown'), '/logs');
  assert.equal(loginDestination('/system?tab=power'), '/system');
  for (const from of [null, {}, '//other/logs?tab=power', 'https://other/logs?tab=power']) {
    assert.equal(loginDestination(from), '/');
  }
});

test('each installation remembers collapse separately and unknown values expand', () => {
  const preferences = ['/', '/admin/', '/admin/pug/'].map(sidebarPreference);
  assert.equal(new Set(preferences.map(({ key }) => key)).size, 3);
  const pref = preferences[0];
  assert.equal(pref.defaultValue, false);
  assert.equal(pref.deserialize('true'), true);
  for (const value of ['false', '', 'undefined', 'broken', undefined]) {
    assert.equal(pref.deserialize(value), false);
  }
});

test('sidebar asks the active editor before normal navigation and preserves new-tab clicks', () => {
  const visits: string[] = [];
  const guard: NavigationGuard = { current: to => visits.push(to) };
  function click(change: Partial<MouseEvent<HTMLAnchorElement>>) {
    let prevented = false;
    const event = { button: 0, preventDefault() { prevented = true; }, ...change };
    intercept(guard, '/system', event as MouseEvent<HTMLAnchorElement>);
    return prevented;
  }
  assert.equal(click({}), true);
  for (const change of [{ button: 1 }, { ctrlKey: true }, { metaKey: true }, { altKey: true },
    { shiftKey: true }, { defaultPrevented: true }]) assert.equal(click(change), false);
  guard.current = null;
  assert.equal(click({}), false);
  assert.deepEqual(visits, ['/system']);
});
