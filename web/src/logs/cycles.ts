type PowerEvent = { kind: 'boot' | 'shutdown'; time: number };
export type HistoryData = { timezone: string; time: number; uptime: number | null; records: PowerEvent[] };
type Cycle = { started: number | null; stopped: number | null; liveSeconds: number | null };

export function powerCycles({ records, time, uptime }: HistoryData) {
  const cycles: Cycle[] = [];
  // A shutdown and the following boot can share a second. Visit the newer boot first.
  const events = records.toSorted((a, b) => b.time - a.time || a.kind.localeCompare(b.kind));
  for (const [index, event] of events.entries()) {
    const previous = events[index - 1];
    if (previous?.time === event.time && previous.kind === event.kind) continue;

    // Only adjacent shutdown/boot pairs establish an interval. Keep incomplete rows visible.
    const row = cycles.at(-1);
    if (event.kind === 'shutdown') {
      cycles.push({ started: null, stopped: event.time, liveSeconds: null });
    } else if (row?.started === null) {
      row.started = event.time;
    } else {
      cycles.push({ started: event.time, stopped: null, liveSeconds: null });
    }
  }

  const latest = cycles[0];
  const boot = uptime !== null && uptime >= 0 && uptime <= time ? time - uptime : null;
  // wtmp may record startup after the kernel starts. Whole-second samples can differ by one.
  if (latest?.stopped === null && latest.started !== null && latest.started <= time
      && (boot === null || latest.started >= boot - 1)) {
    latest.liveSeconds = boot === null ? time - latest.started : uptime;
  } else if (boot !== null && (latest?.stopped ?? latest?.started ?? 0) <= boot) {
    cycles.unshift({ started: boot, stopped: null, liveSeconds: uptime });
  }
  return cycles;
}

export function clockDuration(seconds: number) {
  const days = Math.floor(seconds / 86400);
  const clock = [Math.floor(seconds / 3600) % 24, Math.floor(seconds / 60) % 60, Math.floor(seconds) % 60]
    .map(part => String(part).padStart(2, '0')).join(':');
  return days ? `${days} 天 ${clock}` : clock;
}
