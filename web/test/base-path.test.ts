import { strict as assert } from 'node:assert';
import { readFile } from 'node:fs/promises';
import { test } from 'node:test';
import { build, createServer } from 'vite';
import { devBase } from '../vite.config.ts';
import { request } from '../src/api/client.ts';
import { basePath, localPath } from '../src/shared/path.ts';

test('development paths normalize a single trailing slash and reject unsafe segments', () => {
  assert.equal(devBase(), '/');
  assert.equal(devBase('/'), '/');
  assert.equal(devBase('/Admin/_a-B.~1'), '/Admin/_a-B.~1/');
  assert.equal(devBase('/admin/pug/'), '/admin/pug/');
  for (const path of ['//', '/admin//pug', 'relative', '/a/.', '/a/../b', '/a%2Fb', '/a?', '/x"']) {
    assert.throws(() => devBase(path), /Invalid PUG_BASE_PATH/);
  }
});

test('router, SSE, mascot and API use the same base on a nested deep link', async (t) => {
  const fetch = t.mock.method(globalThis, 'fetch', async () => Response.json({}));
  t.after(() => { Reflect.deleteProperty(globalThis, 'document'); });
  for (const prefix of ['/', '/tools/admin/pug/']) {
    Object.defineProperty(globalThis, 'document', {
      configurable: true,
      value: { baseURI: 'https://host.invalid' + prefix, URL: 'https://host.invalid' + prefix + 'system' },
    });
    assert.equal(basePath(), prefix);
    assert.equal(localPath('pug.svg'), prefix + 'pug.svg');
    assert.equal(localPath('api/status'), prefix + 'api/status');
    await request('reboot/history');
    assert.equal(fetch.mock.calls.at(-1)?.arguments[0], prefix + 'api/reboot/history');
  }
});

test('Vite prefixes its development entrypoint and preserves the API prefix for the proxy', async () => {
  process.env.PUG_BASE_PATH = '/admin/pug';
  const vite = await createServer({
    server: { middlewareMode: true, ws: false, watch: null, preTransformRequests: false },
    optimizeDeps: { noDiscovery: true },
    cacheDir: 'node_modules/.vite-test',
    logLevel: 'silent',
  });
  try {
    const source = await readFile('index.html', 'utf8');
    const html = await vite.transformIndexHtml('/index.html', source, '/admin/pug/reboot');
    assert.ok(html.includes('<base href="/admin/pug/" />'));
    assert.ok(html.includes('src="/admin/pug/src/main.tsx"'));
    assert.ok(html.includes('href="/admin/pug/pug.svg"'));
    assert.equal(vite.config.server.proxy?.['/admin/pug/api'], 'http://127.0.0.1:19528');
  } finally {
    await vite.close();
  }
});

test('production index keeps the exact server placeholder and relative asset references', async () => {
  process.env.PUG_BASE_PATH = '/dev/only';
  const result = await build({ build: { write: false }, logLevel: 'silent' });
  assert.ok('output' in result);
  const index = result.output.find((file) => file.fileName === 'index.html');
  assert.equal(index?.type, 'asset');
  const html = String(index.source);
  assert.equal(html.split('<base href="/" />').length, 2);
  assert.ok(html.includes('href="./pug.svg"'));
  assert.ok(html.includes('src="./assets/'));
  assert.ok(html.includes('href="./assets/'));
  assert.ok(!html.includes('/dev/only'));
});
