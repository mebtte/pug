import { strict as assert } from 'node:assert';
import { test } from 'node:test';
import type { Snapshot } from '../src/api/types.ts';
import { size, usage, uptime, localTime } from '../src/shared/format.ts';
import { append, type Point } from '../src/status/history.ts';
import { defaultDays, periods, trafficPeriod } from '../src/status/periods.ts';
import { chartDays, chartScale, dateTicks, totalLine } from '../src/status/traffic/chart.ts';
import { validHostname } from '../src/system/hostname.ts';

function sample(time: number): Snapshot {
  return {
    time, hostname: 'pug', os: 'Ubuntu', arch: 'arm64', kernel: 'test', timezone: 'UTC', uptime: time,
    cpu: { cores: 2, model: 'ARM', usage: 10, load: [0, 0, 0] },
    memory: { used: 1, available: 3, total: 4 },
    swap: { used: 0, total: 0 }, disks: [],
    network: { rx: 8, tx: 10, rxRate: 4, txRate: 5, since: null, periods: [] },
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

test('traffic uses the selected physical interface totals and the first host sample', () => {
  const snapshot = sample(Date.parse('2026-01-01T23:45:00Z') / 1000);
  snapshot.timezone = 'Asia/Shanghai';
  snapshot.network.since = Date.parse('2025-12-30T19:07:00Z') / 1000;
  snapshot.network.periods = [
    { days: 7, rx: 8, tx: 10, incomplete: true },
    { days: 1, rx: 0, tx: 3, incomplete: false },
  ];
  assert.equal(defaultDays, 7);
  assert.deepEqual(periods.map(item => Number(item.value)), [1, 3, 7, 30, 90]);
  assert.deepEqual(trafficPeriod(snapshot, defaultDays),
    { days: 7, rx: 8, tx: 10, incomplete: true, start: '2025-12-31 03:07' });
  assert.deepEqual(trafficPeriod(snapshot, 1),
    { days: 1, rx: 0, tx: 3, incomplete: false, start: '2026-01-02' });
  assert.equal(trafficPeriod(snapshot, 90), null);
});

test('traffic counts host calendar dates across daylight saving and keeps rates when history is missing', () => {
  const snapshot = sample(Date.parse('2026-03-09T04:15:00Z') / 1000);
  snapshot.timezone = 'America/New_York';
  snapshot.network.periods = [{ days: 3, rx: 1, tx: 2, incomplete: false }];
  assert.equal(trafficPeriod(snapshot, 3)?.start, '2026-03-07');
  Object.assign(snapshot.network, { periods: [], rx: null, tx: null });
  assert.equal(trafficPeriod(snapshot, defaultDays), null);
  assert.equal(append([], snapshot)[0].rx, 4);
});

test('daily traffic keeps calendar gaps and overlays live totals only on the matching host day', () => {
  const snapshot = sample(Date.parse('2026-01-01T23:45:00Z') / 1000);
  snapshot.timezone = 'Asia/Shanghai';
  snapshot.network.periods = [
    { days: 7, rx: 44, tx: 22, incomplete: true },
    { days: 1, rx: 8, tx: 4, incomplete: false },
  ];
  const report = { today: '2026-01-02', daily: [
    { date: '2025-12-26', rx: 20, tx: 40, incomplete: false },
    { date: '2025-12-27', rx: 0, tx: 0, incomplete: false },
    { date: '2026-01-01', rx: 36, tx: 18, incomplete: true },
    { date: '2026-01-02', rx: 6, tx: 3, incomplete: false },
  ] };
  const days = chartDays(report, snapshot, defaultDays);
  assert.equal(days.length, 7);
  assert.equal(days[0].date, '2025-12-27');
  assert.equal(days[0].usage?.rx, 0);
  assert.equal(days[1].usage, undefined);
  assert.equal(days[5].usage?.incomplete, true);
  assert.equal(days[5].usage?.tx, 18);
  assert.equal(days[6].usage?.rx, 8);
  snapshot.time += 86400;
  assert.equal(chartDays(report, snapshot, 1)[0].usage?.rx, 6);
  assert.equal(chartDays(report, snapshot, 90)[0].date, '2025-10-05');
});

test('restored daily traffic uses the target host calendar from its first sample', () => {
  const target = sample(Date.parse('2026-01-01T02:00:00Z') / 1000);
  target.timezone = 'America/Los_Angeles';
  target.network.periods = [{ days: 1, rx: 12, tx: 3, incomplete: false }];
  const days = chartDays({ today: '2025-12-31', daily: [] }, target, defaultDays);
  assert.equal(days.at(-1)?.usage?.rx, 12);
  assert.ok(days.slice(0, -1).every(day => day.usage === undefined));
  assert.equal(trafficPeriod(target, 1)?.start, days.at(-1)?.date);
});

test('daily charts scale download plus upload and break the total line at missing or partial dates', () => {
  const usage = { rx: 1024, tx: 512, incomplete: false };
  const zero = { rx: 0, tx: 0, incomplete: false };
  const days = [
    { date: '2026-01-01', usage },
    { date: '2026-01-02', usage: zero },
    { date: '2026-01-03' },
    { date: '2026-01-04', usage },
    { date: '2026-01-05', usage: { ...usage, tx: 8192, incomplete: true } },
    { date: '2026-01-06', usage },
  ];
  const { peak, ceiling, ticks } = chartScale(days);
  assert.equal(peak, 1536);
  assert.equal(ceiling, 2048);
  assert.deepEqual(ticks, ['2 KiB', '1.5 KiB', '1 KiB', '0.5 KiB', '0']);
  assert.equal(totalLine(days, ceiling), 'M0.5 25L1.5 100M3.5 25M5.5 25');
  assert.ok(chartScale([days[1]]).ceiling > 0);
  assert.deepEqual(dateTicks(1, 7), [0]);
  assert.deepEqual(dateTicks(90, 4), [0, 30, 59, 89]);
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
