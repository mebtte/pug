import { request } from '../api/client.ts';
import type { HistoryData } from './cycles.ts';

export const categories = { auth: '账号', system: '系统', network: '网络', tasks: '定时任务' };
export const results = { success: '成功', failure: '失败', info: '信息' };

export interface LogRecord {
  id: number;
  time: number;
  category: keyof typeof categories;
  result: keyof typeof results;
  action: string;
  detail: string;
  actor: string;
  ip: string | null;
}

export interface LogPage {
  page: number;
  pageSize: number;
  total: number;
  records: LogRecord[];
  timezone: string;
}

export const defaults = { category: '', result: '', days: '90', q: '' };
export type Filters = typeof defaults;

export function readLogs(page: number, filters: Filters, signal?: AbortSignal) {
  // Encode search text as a single value, including IPv6 addresses and task names.
  const params = new URLSearchParams({ page: String(page) });
  if (filters.category) params.set('category', filters.category);
  if (filters.result) params.set('result', filters.result);
  if (filters.days !== defaults.days) params.set('days', filters.days);
  if (filters.q.trim()) params.set('q', filters.q.trim());
  return request<LogPage>(`logs?${params}`, 'GET', undefined, signal);
}

// Host events have a separate source and time range from Pug's audit log.
export function readPowerHistory(signal?: AbortSignal) {
  return request<HistoryData>('reboot/history', 'GET', undefined, signal);
}
