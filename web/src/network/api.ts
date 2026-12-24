import { request } from '../api/client.ts';
import type { AccessPoint, Command, WifiHistory } from './types.ts';

export function scan(name: string) {
  return request<AccessPoint[]>('network/wifi/scan', 'POST', { name }, AbortSignal.timeout(45000));
}

export function apply(name: string, change: Command) {
  return request<void>('network/wifi', 'POST', { name, ...change }, AbortSignal.timeout(120000));
}

export const pageSize = 20;
export function readHistory(page: number, name: string, signal?: AbortSignal) {
  const filter = name ? `&name=${encodeURIComponent(name)}` : '';
  return request<WifiHistory>(`network/history?page=${page}${filter}`, 'GET', undefined, signal);
}

export function historyQuery(opened: boolean, names: string[], page: number, name: string) {
  const live = opened && names.length > 0;
  return {
    queryKey: ['network', 'history', name, page],
    queryFn: ({ signal }: { signal: AbortSignal }) => readHistory(page, name, signal),
    // When the last adapter is removed, check once for records that still need a button.
    enabled: opened || names.length === 0,
    refetchInterval: live ? 8000 : false as const,
    refetchOnWindowFocus: live,
    gcTime: 0,
  };
}
