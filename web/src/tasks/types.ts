export const interpreters = { bash: '/bin/bash', sh: '/bin/sh', python3: '/usr/bin/python3' };
export const frequencies = { daily: '每天', week: '每周', month: '每月', hour: '每小时', step: '每隔', cron: 'Cron' };
export const statuses = {
  running: '运行中', success: '成功', failed: '失败', timeout: '超时', skipped: '已跳过', interrupted: '已中断',
};

export type Plan = { kind: keyof typeof frequencies; enabled: boolean; cron: string };
export type Script = {
  action?: never;
  code: string;
  interpreter: keyof typeof interpreters;
  user: string;
  timeout: number;
};
export const presetNames = { reboot: '重启主机', backup: '备份 Pug' };
export type Preset = { action: 'reboot' } | { action: 'backup'; directory: string; filename?: string };
type Settings = { name: string; plans: Plan[] };
export type Definition = Settings & (Script | Preset);

export type Run = {
  id: number;
  taskId: number;
  action?: Preset['action'];
  name: string;
  user: string;
  trigger: 'manual' | 'scheduled';
  startedAt: number;
  durationMs: number | null;
  status: keyof typeof statuses;
  exitCode: number | null;
  output?: string;
};

type Metadata = {
  id: number;
  revision: string;
  next: number[];
  last: Run | null;
};
export type Summary = Metadata & Settings & (Omit<Script, 'code'> | Preset);
export type Task = Metadata & Definition & { timezone: string };
export type Snapshot = { time: number; timezone: string; users: string[]; tasks: Summary[] };
export type Preview = Pick<Snapshot, 'time' | 'timezone'> & { next: number[] };
