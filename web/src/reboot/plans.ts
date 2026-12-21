import { putRevision } from '../api/revision.ts';

export type Plan = { days: number[]; time: string; enabled: boolean };
export type Change = { revision: string; plans: Plan[] };
export type Schedule = Change & { timezone: string };
export type Draft = { base: Schedule; plans: Plan[] };

export const maxPlans = 32;
export const weekdays = ['周一', '周二', '周三', '周四', '周五', '周六', '周日'];

export function newPlan(): Plan {
  return { enabled: false, time: '03:00', days: [1, 2, 3, 4, 5, 6, 7] };
}

export function daysLabel(days: number[]) {
  return days.length === 7 ? '每天' : days.map((day) => weekdays[day - 1]).join(' ');
}

export function toggleDay(days: number[], day: number) {
  return days.includes(day) ? days.filter((n) => n !== day) : [...days, day].sort((a, b) => a - b);
}

export function validate(plans: Plan[]): string | null {
  if (plans.length > maxPlans) return `最多可添加 ${maxPlans} 条重启计划`;
  const seen = new Map<string, number>();
  for (const [index, plan] of plans.entries()) {
    if (!plan.days.length || new Set(plan.days).size !== plan.days.length ||
        plan.days.some((day) => !Number.isInteger(day) || day < 1 || day > 7)) {
      return `请为第 ${index + 1} 条计划选择有效的执行日期`;
    }
    if (!/^([01]\d|2[0-3]):[0-5]\d$/.test(plan.time)) return `请为第 ${index + 1} 条计划设置有效时间`;
    if (!plan.enabled) continue;
    for (const day of plan.days) {
      const when = `${weekdays[day - 1]} ${plan.time}`;
      const first = seen.get(when);
      if (first) return `第 ${first} 条和第 ${index + 1} 条计划在 ${when} 重复`;
      seen.set(when, index + 1);
    }
  }
  return null;
}

export function edit(base: Schedule, plans: Plan[]): Draft | null {
  const same = plans.length === base.plans.length && plans.every(({ days, time, enabled }, index) => {
    const before = base.plans[index];
    return time === before.time && enabled === before.enabled && days.join() === before.days.join();
  });
  return same ? null : { base, plans };
}

// Plans have no persistent row IDs. Concurrent schedules must be reviewed as a whole.
export function stale(draft: Draft | null, latest: Schedule) {
  return !!draft && (draft.base.revision !== latest.revision || draft.base.timezone !== latest.timezone);
}

export function submission(draft: Draft | null, latest: Schedule): Change | null {
  if (!draft || stale(draft, latest) || validate(draft.plans)) return null;
  return { revision: draft.base.revision, plans: draft.plans };
}

export function update(change: Change) {
  return putRevision('reboot', change, (value): value is Schedule => {
    const info = value as Partial<Schedule> | undefined;
    return typeof info?.revision === 'string' && typeof info.timezone === 'string' && Array.isArray(info.plans);
  });
}
