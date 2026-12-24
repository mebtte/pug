import type { Snapshot } from '../../api/types.ts';
import { daysBefore, hostDate } from '../periods.ts';

type Usage = { rx: number; tx: number; incomplete: boolean };
export type DailyTraffic = { today: string; daily: Array<Usage & { date: string }> };
export type Day = { date: string; usage?: Usage };

export function chartDays(report: DailyTraffic, snapshot: Snapshot, count: number): Day[] {
  const values = new Map<string, Usage>(report.daily.map(row => [row.date, row]));
  // Only merge matching host dates. The status stream and the request may straddle midnight.
  const live = snapshot.network.periods?.find(item => item.days === 1);
  if (live && report.today === hostDate(snapshot)) values.set(report.today, live);
  return Array.from({ length: count }, (_, index) => {
    const date = daysBefore(report.today, count - index - 1);
    return { date, usage: values.get(date) };
  });
}

export function chartScale(days: Day[]) {
  const peak = Math.max(0, ...days.map(({ usage }) =>
    usage && !usage.incomplete ? usage.rx + usage.tx : 0));
  const units = ['B', 'KiB', 'MiB', 'GiB', 'TiB', 'PiB', 'EiB'];
  const index = Math.min(units.length - 1, Math.floor(Math.log2(Math.max(1, peak)) / 10));
  const unit = 1024 ** index;
  // Round the four grid intervals up in one consistent binary unit.
  const quarter = peak / (4 * unit);
  const quantum = quarter >= 100 ? 10 : quarter >= 10 || !index ? 1 : 0.25;
  const step = Math.max(1, Math.ceil(quarter / quantum)) * quantum;
  const ticks = [4, 3, 2, 1].map(i => peak ? `${i * step} ${units[index]}` : '');
  return { peak, ceiling: 4 * step * unit, ticks: [...ticks, '0'] };
}

export function dateTicks(count: number, limit: number) {
  const length = Math.min(count, limit);
  return Array.from({ length }, (_, i) => Math.round(i * (count - 1) / Math.max(1, length - 1)));
}

// Break the line at missing and partial days so the chart only connects confirmed totals.
export function totalLine(days: Day[], ceiling: number) {
  let next = 'M';
  return days.map(({ usage }, index) => {
    if (!usage || usage.incomplete) {
      next = 'M';
      return '';
    }
    const point = `${next}${index + 0.5} ${100 - (usage.rx + usage.tx) / ceiling * 100}`;
    next = 'L';
    return point;
  }).join('');
}
