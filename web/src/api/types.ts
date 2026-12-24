export type Session = { username: string };

export type Usage = { total: number; used: number };

export type Snapshot = {
  hostname: string;
  os: string;
  kernel: string;
  arch: string;
  uptime: number;
  time: number;
  timezone: string;
  cpu: { model: string; cores: number; usage: number; load: number[] };
  memory: Usage & { available: number };
  swap: Usage;
  disks: Array<{ name: string; total: number; used: number | null }>;
  network: {
    rx: number | null;
    tx: number | null;
    rxRate: number;
    txRate: number;
    since: number | null;
    periods: Array<{ days: number; rx: number; tx: number; incomplete: boolean }>;
  };
};

export type Preferences = { hostname: string; timezone: string };

export type SystemChange = Preferences & { revision: string };

export type SystemInfo = SystemChange & { timezones: string[]; time: number };

export type Release = {
  version: string;
  available: boolean;
  notes: string;
  url: string;
  publishedAt: string;
};
