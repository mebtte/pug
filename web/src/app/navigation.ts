import { createContext, useContext, useLayoutEffect, type MouseEvent, type RefObject } from 'react';

type Leave = (to: string) => void;
export type NavigationGuard = RefObject<Leave | null>;
export const SidebarNavigation = createContext<NavigationGuard | null>(null);

// Scope draft confirmation to the mounted page and the two sidebar variants.
// Modified clicks keep the browser's normal behavior, including new tabs.
export function intercept(guard: NavigationGuard, to: string, event: MouseEvent<HTMLAnchorElement>) {
  if (!guard.current || event.defaultPrevented || event.button !== 0 ||
    event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
  event.preventDefault();
  guard.current(to);
}

export function useSidebarNavigation(leave: Leave | null) {
  const guard = useContext(SidebarNavigation);
  useLayoutEffect(() => {
    if (!guard || !leave) return;
    guard.current = leave;
    return () => { guard.current = null; };
  }, [guard, leave]);
}
