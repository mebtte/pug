import { putRevision } from '../api/revision.ts';
import type { SystemChange, SystemInfo } from '../api/types.ts';

function isSystemInfo(value: unknown): value is SystemInfo {
  const info = value as Partial<SystemInfo> | undefined;
  return typeof info?.hostname === 'string' && typeof info.timezone === 'string'
    && typeof info.revision === 'string' && typeof info.time === 'number'
    && Array.isArray(info.timezones);
}

export function update(change: SystemChange) {
  return putRevision('system', change, isSystemInfo);
}
