import { strict as assert } from 'node:assert';
import { test } from 'node:test';
import { changeKind, decode, describe, encode, newRule, ruleProblem, toggle } from '../src/tasks/plans.ts';
import type { Plan } from '../src/tasks/types.ts';

test('all calendar controls round trip to the scheduler without changing paused plans', () => {
  const cases: [Plan['kind'], string, string][] = [
    ['daily', '5 3 * * *', '每天 03:05'],
    ['week', '0 2 * * 1,2,3,4,5', '周一至周五 02:00'],
    ['week', '0 4 * * 6,0', '周末 04:00'],
    ['week', '15 18 * * 1,3,0', '周一 周三 周日 18:15'],
    ['month', '59 23 31 * *', '每月 31 日 23:59'],
    ['hour', '0 * * * *', '每小时第 0 分钟'],
    ['step', '*/15 * * * *', '每 15 分钟'],
    ['cron', '5,25 1-9/2 * 1,6 1-5', '5,25 1-9/2 * 1,6 1-5'],
  ];
  for (const [kind, cron, label] of cases) {
    for (const enabled of [true, false]) {
      const plan = { kind, enabled, cron };
      const rule = decode(plan);
      assert.equal(ruleProblem([rule]), null);
      assert.deepEqual(encode(rule), plan);
      assert.equal(describe(plan), label);
    }
  }
});

test('weekly toggles keep Monday first and switching to custom preserves the expression', () => {
  const weekly = changeKind(newRule(), 'week');
  assert.deepEqual(toggle([1, 3, 0], 2), [1, 2, 3, 0]);
  assert.deepEqual(toggle([2, 6, 0], 0), [2, 6]);
  const custom = changeKind({ ...weekly, time: '09:37', days: [6, 0] }, 'cron');
  assert.equal(custom.cron, '37 9 * * 6,0');
});

test('restored weekly plans keep their controls and paused state after numeric formatting', () => {
  const plan: Plan = { kind: 'week', enabled: false, cron: '00  02 * * 1,5' };
  const rule = decode(plan);
  assert.equal(rule.time, '02:00');
  assert.deepEqual(rule.days, [1, 5]);
  assert.deepEqual(encode(rule), { ...plan, cron: '0 2 * * 1,5' });
});

test('incomplete rules are rejected before preview even while paused', () => {
  const daily = newRule();
  assert.equal(ruleProblem([]), null);
  assert.equal(ruleProblem(Array(32).fill(daily)), null);
  assert.match(ruleProblem(Array(33).fill(daily))!, /32/);
  assert.match(ruleProblem([daily, { ...daily, enabled: false, kind: 'week', days: [] }])!, /计划 2 .*星期/);
  for (const time of ['24:00', '03:60', '2:03', '']) assert.ok(ruleProblem([{ ...daily, time }]));
  for (const cron of ['0 2 *', '* * * * * *', '1'.repeat(257) + ' * * * *']) {
    assert.ok(ruleProblem([{ ...daily, kind: 'cron', cron }]));
  }
});
