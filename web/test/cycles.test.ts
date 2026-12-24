import { strict as assert } from 'node:assert';
import { test } from 'node:test';
import { clockDuration, powerCycles } from '../src/logs/cycles.ts';

const host = { timezone: 'UTC', time: 1200, uptime: 300 };
const boot = (time: number) => ({ kind: 'boot' as const, time });
const shutdown = (time: number) => ({ kind: 'shutdown' as const, time });

test('pair adjacent events newest first and use kernel uptime for the live counter', () => {
  const records = [boot(500), shutdown(906), boot(906), boot(906), shutdown(906)];
  assert.deepEqual(powerCycles({ ...host, records }), [
    { started: 906, stopped: null, liveSeconds: 300 },
    { started: 500, stopped: 906, liveSeconds: null },
  ]);
  assert.equal(records[0].time, 500);
});

test('retain incomplete boots and orphan shutdowns without spanning another event', () => {
  const records = [boot(900), boot(800), shutdown(700), shutdown(600), boot(500), shutdown(400)];
  assert.deepEqual(powerCycles({ ...host, records }), [
    { started: 900, stopped: null, liveSeconds: 300 },
    { started: 800, stopped: null, liveSeconds: null },
    { started: null, stopped: 700, liveSeconds: null },
    { started: 500, stopped: 600, liveSeconds: null },
    { started: null, stopped: 400, liveSeconds: null },
  ]);
});

test('supply the current boot from host uptime when the log is stale', () => {
  assert.deepEqual(powerCycles({ ...host, records: [boot(200)] }), [
    { started: 900, stopped: null, liveSeconds: 300 },
    { started: 200, stopped: null, liveSeconds: null },
  ]);
  assert.deepEqual(powerCycles({ ...host, records: [], uptime: 0 }), [
    { started: 1200, stopped: null, liveSeconds: 0 },
  ]);
});

test('fall back to the host clock when uptime is unavailable and reject future starts', () => {
  const data = { ...host, uptime: null };
  assert.deepEqual(powerCycles({ ...data, records: [] }), []);
  assert.equal(powerCycles({ ...data, records: [boot(1000)] })[0].liveSeconds, 200);
  assert.equal(powerCycles({ ...data, records: [boot(1300)] })[0].liveSeconds, null);
});

test('show elapsed seconds, carrying complete days separately', () => {
  assert.equal(clockDuration(0), '00:00:00');
  assert.equal(clockDuration(61.8), '00:01:01');
  assert.equal(clockDuration(86399), '23:59:59');
  assert.equal(clockDuration(2 * 86400 + 3723), '2 天 01:02:03');
});
