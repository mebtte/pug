import type { Session } from './types.ts';
import type { QueryClient } from '@tanstack/react-query';
import { localPath } from '../shared/path.ts';

let lifetime = new AbortController();

export function requestId() {
  // getRandomValues works for a local HTTP panel as well as secure origins.
  return Array.from(crypto.getRandomValues(new Uint8Array(16)), byte => byte.toString(16).padStart(2, '0')).join('');
}

// Invalidate outstanding responses even when the same administrator signs in again.
export function replaceSession(client: QueryClient, session: Session | null) {
  void client.cancelQueries({ queryKey: ['session'] });
  lifetime.abort();
  lifetime = new AbortController();
  client.setQueryData(['session'], session);
}

export class ApiError extends Error {
  readonly status: number;
  readonly current?: unknown;
  constructor(status: number, message: string, current?: unknown) {
    super(message);
    this.status = status;
    this.current = current;
  }
}

export async function request<T>(
  path: string,
  method: 'GET' | 'POST' | 'PUT' = 'GET',
  body?: object,
  signal?: AbortSignal,
): Promise<T> {
  const scope = signal ? AbortSignal.any([lifetime.signal, signal]) : lifetime.signal;
  const res = await fetch(localPath(`api/${path}`), {
    method,
    signal: scope,
    credentials: 'same-origin',
    headers: method === 'GET' ? {} : { 'Content-Type': 'application/json', 'X-Pug-Request': '1' },
    body: body && JSON.stringify(body),
  });
  if (!res.ok) {
    const { error, current } = await res.json().catch(() => ({}));
    scope.throwIfAborted();
    if (res.status === 401 && path !== 'login' && path !== 'session') {
      window.dispatchEvent(new Event('pug:expired'));
    }
    throw new ApiError(res.status, error || `请求失败 (${res.status})`, current);
  }
  const result = res.status === 204 ? undefined : await res.json();
  scope.throwIfAborted();
  return result;
}

export async function readSession(signal?: AbortSignal): Promise<Session | null> {
  try {
    return await request<Session>('session', 'GET', undefined, signal);
  } catch (err) {
    if (err instanceof ApiError && err.status === 401) return null;
    throw err;
  }
}

export function message(error: unknown) {
  if (!(error instanceof ApiError)) return '连接失败, 请检查网络和 Pug 服务状态';
  if (error.status === 429) return '请求过于频繁, 请稍后再试';
  return error.message;
}
