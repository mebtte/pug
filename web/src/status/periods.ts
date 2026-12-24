import type { Snapshot } from '../api/types.ts';
import { localTime } from '../shared/format.ts';

export const defaultDays = 7;
export const periods = [1, 3, 7, 30, 90].map(days => ({
  value: String(days),
  label: days === 1 ? '今天' : `近 ${days} 天`,
}));

export function hostDate({ time, timezone }: Snapshot) {
  return localTime(time, timezone).slice(0, 10);
}

// Work in host calendar dates, including days with daylight saving transitions.
export function daysBefore(date: string, offset: number) {
  const day = new Date(date);
  day.setUTCDate(day.getUTCDate() - offset);
  return day.toISOString().slice(0, 10);
}

export function trafficPeriod(snapshot: Snapshot, days: number) {
  const { network, timezone } = snapshot;
  const period = network.periods?.find(item => item.days === days);
  if (!period) return null;

  const first = daysBefore(hostDate(snapshot), days - 1);
  const since = network.since == null ? '' : localTime(network.since, timezone).slice(0, 16);
  return { ...period, start: since >= first ? since : first };
}
