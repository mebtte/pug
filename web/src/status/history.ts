import type { Snapshot } from '../api/types.ts';
import { usage } from '../shared/format.ts';

export interface Point {
  time: number;
  cpu: number;
  memory: number;
  tx: number;
  rx: number;
}

export const interval = 60;

export function append(history: Point[], snapshot: Snapshot): Point[] {
  const { time, cpu, memory, network } = snapshot;
  // A reconnect may deliver the latest reading twice. A long outage starts a new series.
  const last = history.at(-1);
  const recent = last && time >= last.time && time - last.time < 10
    ? history.filter((item) => item.time >= time - interval && item.time < time) : [];
  return [...recent, { time, cpu: cpu.usage, memory: usage(memory), tx: network.txRate, rx: network.rxRate }];
}
