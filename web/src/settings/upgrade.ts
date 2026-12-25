import { ApiError, request, requestId } from '../api/client.ts';

export type Target = { id: string; version: string };
type UpdateStatus = {
  current: string;
  job: (Target & { state: 'running' | 'succeeded' | 'failed' | 'unknown' }) | null;
};
type Result = { state: 'succeeded' | 'failed' | 'unknown'; current?: string };

export async function startUpgrade(version: string): Promise<Target> {
  const target = { id: requestId(), version };
  try {
    await request('update', 'POST', { ...target, confirm: true }, AbortSignal.timeout(15_000));
  } catch (error) {
    // A restart or proxy interruption may hide an accepted POST. Keep its original ID for readback.
    if (error instanceof ApiError && ![408, 502, 503, 504].includes(error.status)) throw error;
  }
  return target;
}

function status(signal: AbortSignal) {
  return request<UpdateStatus>('update/status', 'GET', undefined,
    AbortSignal.any([signal, AbortSignal.timeout(5_000)]));
}

export async function runningUpgrade(signal: AbortSignal): Promise<Target | null> {
  const { job } = await status(signal);
  return job?.state === 'running' ? job : null;
}

export async function waitForUpgrade(target: Target, signal: AbortSignal): Promise<Result> {
  // Allow for the download, service restart, health check and possible rollback.
  const started = performance.now();
  while (!signal.aborted && performance.now() - started < 600_000) {
    try {
      const { current, job } = await status(signal);
      if (job?.id === target.id && job.version === target.version) {
        if (job.state === 'failed' || job.state === 'unknown') return { state: job.state, current };
        // The new process can answer before the updater commits its rollback backup.
        if (job.state === 'succeeded') {
          return { state: current === target.version ? 'succeeded' : 'unknown', current };
        }
      } else if (performance.now() - started >= 30_000) {
        return { state: 'unknown', current };
      }
    } catch (error) {
      if (error instanceof ApiError && [401, 403].includes(error.status)) break;
    }
    if (!signal.aborted) await new Promise(resolve => setTimeout(resolve, 2_000));
  }
  return { state: 'unknown' };
}
