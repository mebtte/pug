import { strict as assert } from 'node:assert';
import { test } from 'node:test';
import type { Snapshot } from '../src/api/types.ts';
import { size, usage, uptime, localTime } from '../src/shared/format.ts';
import { append, type Point } from '../src/status/history.ts';
import { validHostname } from '../src/system/hostname.ts';

function sample(time: number): Snapshot {
  return {
    time, hostname: 'pug', os: 'Ubuntu', arch: 'arm64', kernel: 'test', timezone: 'UTC', uptime: time,
    cpu: { cores: 2, model: 'ARM', usage: 10, load: [0, 0, 0] },
    memory: { used: 1, available: 3, total: 4 },
    swap: { used: 0, total: 0 }, disks: [],
    network: { rx: 8, tx: 10, rxRate: 4, txRate: 5 },
  };
}

test('only the latest 60 seconds are displayed, even after reconnects', () => {
  let points: Point[] = [];
  for (let i = 0; i < 100; i += 2) points = append(points, sample(i));
  assert.equal(points.length, 31);
  assert.deepEqual(points[0], { time: 38, cpu: 10, memory: 25, tx: 5, rx: 4 });
  assert.deepEqual(append(points, sample(98)), points);
  assert.equal(append(points, sample(120)).length, 1);
  assert.equal(append(points, sample(2)).length, 1);
});

test('byte, percentage and duration formats handle zero and long uptime', () => {
  assert.equal(usage({ used: 0, total: 0 }), 0);
  assert.equal(usage({ used: 101, total: 100 }), 100);
  assert.equal(size(0), '0 B');
  assert.equal(size(1536), '1.5 KiB');
  assert.equal(size(2 ** 40), '1 TiB');
  assert.equal(uptime(0), '0 秒');
  assert.equal(uptime(90060), '1 天 1 小时 1 分');
});

test('time preview uses the selected timezone and survives unknown aliases', () => {
  assert.equal(localTime(1704067200, 'Asia/Shanghai'), '2024-01-01 08:00:00');
  assert.equal(localTime(1704067200, 'unknown/alias'), '2024-01-01 00:00:00 UTC');
});

test('hostname constraints match a 64-byte system limit and 63-byte DNS labels', () => {
  for (const host of ['vm-01', 'a', 'Pug.home', 'a'.repeat(61) + '.cn']) assert.ok(validHostname(host));
  for (const host of ['', '-pug', 'vm-.lan', 'a..b', 'x y', 'vm/foo', 'a'.repeat(64), 'a'.repeat(62) + '.cn']) {
    assert.equal(validHostname(host), false);
  }
});
