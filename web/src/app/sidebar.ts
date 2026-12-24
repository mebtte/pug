import { Activity, CalendarClock, Network, ScrollText, Server, Settings } from 'lucide-react';

export const pages = [
  { to: '/', label: '状态', icon: Activity },
  { to: '/network', label: '网络', icon: Network },
  { to: '/tasks', label: '定时任务', icon: CalendarClock },
  { to: '/logs', label: '日志', icon: ScrollText },
  { to: '/system', label: '系统', icon: Server },
  { to: '/settings', label: '设置', icon: Settings },
];

// Restore only recognized panel destinations after a login, including the power log tab.
export function loginDestination(from: unknown) {
  if (typeof from !== 'string') return '/';
  const [path, query] = from.split('?');
  if (path === '/logs' && new URLSearchParams(query).get('tab') === 'power') return '/logs?tab=power';
  return pages.find(page => page.to === path)?.to ?? '/';
}

// Multiple installations served from one origin should remember their own layout.
export function sidebarPreference(base: string) {
  return {
    key: `pug:${base}:sidebar-collapsed`,
    defaultValue: false,
    getInitialValueInEffect: false,
    deserialize: (value?: string) => value === 'true',
  };
}
