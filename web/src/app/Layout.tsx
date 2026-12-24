import { useEffect, useRef, useState, type ReactNode } from 'react';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import { ActionIcon, Drawer, Tooltip } from '@mantine/core';
import { useLocalStorage, useMediaQuery } from '@mantine/hooks';
import { ChevronLeft, ChevronRight, LogOut, Menu, UserRound } from 'lucide-react';
import { NavLink, useLocation } from 'react-router';
import { replaceSession, request } from '../api/client';
import { Failure } from '../shared/Feedback';
import { Brand } from '../shared/Brand';
import { basePath } from '../shared/path';
import { pages, sidebarPreference } from './sidebar';
import { intercept, SidebarNavigation, type NavigationGuard } from './navigation';
import styles from './app.module.css';

const tooltipEvents = { hover: true, focus: true, touch: false };

export function Layout({ username, children }: { username: string; children: ReactNode }) {
  const [opened, setOpened] = useState(false);
  const guard: NavigationGuard = useRef(null);
  const mobile = useMediaQuery('(max-width: 48em)');
  const [collapsed, setCollapsed] = useLocalStorage<boolean>(sidebarPreference(basePath()));
  const toggleLabel = collapsed ? '展开侧边栏' : '收起侧边栏';
  const client = useQueryClient();
  const location = useLocation();

  useEffect(() => {
    if (!mobile) setOpened(false);
  }, [mobile]);

  useEffect(() => {
    const title = pages.find((page) => page.to === location.pathname)?.label;
    document.title = title ? `${title} · Pug` : 'Pug';
    window.scrollTo(0, 0);
  }, [location.pathname]);

  const logout = useMutation({
    mutationFn: () => request('logout', 'POST', {}),
    onSuccess: () => replaceSession(client, null),
  });

  const navigation = (compact: boolean) => (
    <div className={styles.navContent}>
      <nav aria-label="主导航" className={styles.nav}>
        {pages.map(({ to, label, icon: Icon }) => (
          <Tooltip key={to} label={label} disabled={!compact} events={tooltipEvents} position="right" offset={13}>
            <NavLink to={to} aria-label={label} onClick={event => {
              intercept(guard, to, event);
              setOpened(false);
            }}>
              <Icon size={19} strokeWidth={1.9} />{!compact && label}
            </NavLink>
          </Tooltip>
        ))}
      </nav>
      <div className={styles.footer}>
        {!compact && logout.error && <Failure error={logout.error} />}
        <div className={styles.identity}>
          {!compact && <>
            <span><UserRound size={17} /></span>
            <strong title={username}>{username}</strong>
          </>}
          <Tooltip label="退出登录" events={tooltipEvents} position={compact ? 'right' : 'top'}>
            <ActionIcon aria-label="退出登录" variant="subtle" color="gray" size="lg"
              loading={logout.isPending} onClick={() => logout.mutate()}>
              <LogOut size={17} />
            </ActionIcon>
          </Tooltip>
        </div>
      </div>
    </div>
  );

  return (
    <div className={styles.app} data-collapsed={collapsed}>
      <aside className={styles.sidebar} id="sidebar">
        <div className={styles.logo}><Brand compact={collapsed} /></div>
        <Tooltip label={toggleLabel} events={tooltipEvents} position="bottom" openDelay={300}>
          <ActionIcon variant="default" radius="xl" size={28} className={styles.toggle}
            aria-label={toggleLabel} aria-expanded={!collapsed} aria-controls="sidebar"
            onClick={() => setCollapsed(!collapsed)}>
            {collapsed ? <ChevronRight size={16} /> : <ChevronLeft size={16} />}
          </ActionIcon>
        </Tooltip>
        {navigation(collapsed)}
      </aside>
      <header className={styles.mobileBar}>
        <Brand />
        <ActionIcon variant="subtle" color="dark" size="lg" aria-label="打开菜单"
          onClick={() => setOpened(true)}><Menu size={22} /></ActionIcon>
      </header>
      {mobile && (
        <Drawer title={<Brand />} opened={opened} position="left" size={260}
          onClose={() => setOpened(false)} closeButtonProps={{ 'aria-label': '关闭菜单' }}
          classNames={{ content: styles.drawer, body: styles.drawerBody }}>
          {navigation(false)}
        </Drawer>
      )}
      <main className={styles.main}>
        {collapsed && !opened && logout.error && <Failure error={logout.error} />}
        <SidebarNavigation value={guard}>{children}</SidebarNavigation>
      </main>
    </div>
  );
}
