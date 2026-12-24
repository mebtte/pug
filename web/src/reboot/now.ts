import { ApiError, request } from '../api/client.ts';

export async function rebootNow(): Promise<'accepted' | 'unknown'> {
  try {
    await request<void>('reboot/now', 'POST', { confirm: true }, AbortSignal.timeout(15_000));
    return 'accepted';
  } catch (error) {
    // Shutdown can interrupt the response after systemd has accepted the request.
    if (error instanceof ApiError && error.status !== 502 && error.status !== 504) throw error;
    return 'unknown';
  }
}

const interval = 4_000;
const deadline = 120_000;

// A live HTTP response can still come from the old boot. Compare kernel uptime
// to monotonic time since confirmation, including time spent submitting the POST.
export function watchReboot(started: number, report: (restarted: boolean) => void) {
  const controller = new AbortController();
  const expires = started + deadline;
  let timer = setTimeout(check, interval);
  const timeout = setTimeout(() => finish(false), Math.max(0, expires - performance.now()));

  function stop() {
    clearTimeout(timer);
    clearTimeout(timeout);
    controller.abort();
  }

  function finish(restarted: boolean) {
    if (controller.signal.aborted) return;
    stop();
    report(restarted);
  }

  async function check() {
    if (performance.now() >= expires) return finish(false);
    const signal = AbortSignal.any([controller.signal, AbortSignal.timeout(interval)]);
    try {
      const { uptime } = await request<{ uptime: number | null }>('reboot/history', 'GET', undefined, signal);
      const elapsed = performance.now() - started;
      if (!signal.aborted && elapsed < deadline && typeof uptime === 'number' &&
          Number.isSafeInteger(uptime) && uptime >= 0 && uptime * 1000 <= elapsed) {
        return finish(true);
      }
    } catch (error) {
      // During shutdown only read-only probes are retried. The API client handles session expiry.
      if (error instanceof ApiError && (error.status === 401 || error.status === 403)) return finish(false);
    }
    if (!controller.signal.aborted) timer = setTimeout(check, interval);
  }

  return stop;
}
