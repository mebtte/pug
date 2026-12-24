import { localTime } from '../shared/format.ts';
import type { Snapshot } from './types.ts';

export const taskOrders = [
  { value: 'none', label: '默认排序' },
  { value: 'ascending', label: '时分升序' },
  { value: 'descending', label: '时分降序' },
] as const;
export type TaskOrder = typeof taskOrders[number]['value'];

// Restore this installation's sort choice before showing the first row.
export function taskOrderPreference(base: string) {
  return {
    key: `pug:${base}:task-order`,
    defaultValue: 'none' as const,
    getInitialValueInEffect: false,
    serialize: (order: TaskOrder) => order,
    deserialize: (value?: string) => taskOrders.find(item => item.value === value)?.value ?? 'none',
  };
}

export function taskRows({ tasks, timezone }: Snapshot, order: TaskOrder) {
  // Use the displayed host time so all plan types share the scheduler's next run.
  const rows = tasks.map(task => {
    const next = task.next.length ? localTime(task.next[0], timezone).slice(0, 16) : '';
    return { task, next, time: next.slice(11) };
  });
  if (order === 'none') return rows;

  // Keep ties in list order and tasks without a next run last in both directions.
  const direction = order === 'ascending' ? 1 : -1;
  return rows.sort((a, b) => {
    if (!a.time) return b.time ? 1 : 0;
    if (!b.time) return -1;
    return direction * a.time.localeCompare(b.time);
  });
}
