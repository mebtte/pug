import { strict as assert } from 'node:assert';
import { test, type TestContext } from 'node:test';
import { setImmediate } from 'node:timers/promises';
import { rebootNow, watchReboot } from '../src/reboot/now.ts';

function clock(t: TestContext) {
  let now = 10_000;
  t.mock.timers.enable({ apis: ['setTimeout'] });
  t.mock.method(performance, 'now', () => now);
  return async (ms: number) => {
    now += ms;
    t.mock.timers.tick(ms);
    await setImmediate();
  };
}

test('a lost POST response triggers only GET probes until a fresh boot is observed', async t => {
  const tick = clock(t);
  const samples = [600, null, undefined, -1, 1.5, '2', 3];
  const api = t.mock.method(globalThis, 'fetch', async () => Response.json({ uptime: samples.shift() }));
  api.mock.mockImplementationOnce(async () => { throw new TypeError('connection reset'); });
  api.mock.mockImplementationOnce(async () => { throw new TypeError('offline'); }, 1);
  api.mock.mockImplementationOnce(async () => new Response(null, { status: 503 }), 2);
  const result = t.mock.fn();
  const started = performance.now();
  assert.equal(await rebootNow(), 'unknown');
  watchReboot(started, result);
  for (let i = 0; i < 9; i++) {
    assert.equal(result.mock.callCount(), 0);
    await tick(4_000);
  }
  assert.deepEqual(result.mock.calls.map(call => call.arguments), [[true]]);
  await tick(120_000);
  assert.equal(result.mock.callCount(), 1);
  const requests = api.mock.calls.map(({ arguments: [url, options] }) => [url, options?.method]);
  assert.deepEqual(requests, [['/api/reboot/now', 'POST'], ...Array(9).fill(['/api/reboot/history', 'GET'])]);
});

for (const reason of ['deadline', 'unmount']) {
  test(`a pending reboot check is cancelled at ${reason}`, async t => {
    const tick = clock(t);
    let respond!: (value: Response) => void;
    const api = t.mock.method(globalThis, 'fetch', () => new Promise<Response>(resolve => { respond = resolve; }));
    const result = t.mock.fn();
    const started = performance.now();
    await tick(15_000);
    const stop = watchReboot(started, result);
    await tick(4_000);
    const signal = api.mock.calls[0].arguments[1]?.signal;
    assert.equal(signal?.aborted, false);
    if (reason === 'unmount') stop();
    await tick(101_000);
    assert.equal(signal?.aborted, true);
    respond(Response.json({ uptime: 3 }));
    await tick(120_000);
    assert.equal(api.mock.callCount(), 1);
    assert.deepEqual(result.mock.calls.map(call => call.arguments), reason === 'deadline' ? [[false]] : []);
  });
}

test('an expired session ends the checks and triggers session validation', async t => {
  const tick = clock(t);
  const window = new EventTarget();
  Object.defineProperty(globalThis, 'window', { value: window, configurable: true });
  t.after(() => { Reflect.deleteProperty(globalThis, 'window'); });
  const expired = t.mock.fn();
  window.addEventListener('pug:expired', expired);
  const api = t.mock.method(globalThis, 'fetch', async () => Response.json({}, { status: 401 }));
  const result = t.mock.fn();
  watchReboot(performance.now(), result);
  await tick(4_000);
  await tick(120_000);
  assert.equal(expired.mock.callCount(), 1);
  assert.equal(api.mock.callCount(), 1);
  assert.deepEqual(result.mock.calls.map(call => call.arguments), [[false]]);
});
