import { Activity, CalendarClock, Server, Settings } from 'lucide-react';

export const pages = [
  { to: '/', label: '状态', icon: Activity },
  { to: '/reboot', label: '重启计划', icon: CalendarClock },
  { to: '/system', label: '系统', icon: Server },
  { to: '/settings', label: '设置', icon: Settings },
];

// Multiple installations served from one origin should remember their own layout.
export function sidebarPreference(base: string) {
  return {
    key: `pug:${base}:sidebar-collapsed`,
    defaultValue: false,
    getInitialValueInEffect: false,
    deserialize: (value?: string) => value === 'true',
  };
}
