import type { Usage } from '../api/types.ts';

export function size(bytes: number): string {
  const units = ['B', 'KiB', 'MiB', 'GiB', 'TiB', 'PiB', 'EiB'];
  const index = Math.min(units.length - 1, Math.floor(Math.log2(Math.max(bytes, 1)) / 10));
  const value = Number((bytes / 1024 ** index).toFixed(1));
  return `${value} ${units[index]}`;
}

export function usage({ total, used }: Usage): number {
  return total > 0 ? Math.min(100, Math.max(0, used / total * 100)) : 0;
}

export function uptime(seconds: number) {
  const minutes = Math.floor(seconds / 60);
  const hours = Math.floor(minutes / 60);
  const days = Math.floor(hours / 24);
  return [
    days && `${days} 天`,
    hours && `${hours % 24} 小时`,
    minutes || hours ? `${minutes % 60} 分` : `${seconds} 秒`,
  ].filter(Boolean).join(' ');
}

// Format the server instant in the selected zone regardless of the browser timezone.
export function localTime(timestamp: number, timezone: string): string {
  const date = new Date(timestamp * 1000);
  try {
    return date.toLocaleString('sv-SE', { timeZone: timezone });
  } catch {
    // Some zone aliases on newer servers are unknown to older browsers.
    return date.toISOString().slice(0, 19).replace('T', ' ') + ' UTC';
  }
}
