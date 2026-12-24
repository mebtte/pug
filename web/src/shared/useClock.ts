import { useEffect, useState } from 'react';

// Advance the latest host sample by elapsed seconds, regardless of the browser's time zone.
export function useClock(seconds: number, updatedAt: number) {
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    const timer = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(timer);
  }, []);
  return seconds + Math.max(0, Math.floor((now - updatedAt) / 1000));
}
