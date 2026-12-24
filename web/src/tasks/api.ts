import { ApiError, request } from '../api/client.ts';
import { definition, sameTask, type Draft } from './form.ts';
import type { Run, Summary, Task } from './types.ts';

export type Command =
  | { kind: 'save'; draft: Draft; requestId: string }
  | { kind: 'run'; task: Summary; requestId: string }
  | { kind: 'delete'; task: Summary };

export function requestId() {
  // getRandomValues works for a local HTTP panel as well as secure origins.
  return Array.from(crypto.getRandomValues(new Uint8Array(16)), byte => byte.toString(16).padStart(2, '0')).join('');
}

export function uncertain(error: unknown) {
  if (error instanceof ApiError) return [408, 500, 502, 503, 504].includes(error.status);
  return error instanceof Error && error.name !== 'AbortError';
}

export function readTask(id: number) {
  return request<Task>(`tasks/${id}`, 'GET', undefined, AbortSignal.timeout(10_000));
}

// A missing record can mean the request is in flight or its history has expired.
export async function lookupRun({ task, requestId }: Extract<Command, { kind: 'run' }>) {
  try {
    return await request<Run>(`tasks/${task.id}/run?requestId=${requestId}`, 'GET',
      undefined, AbortSignal.timeout(10_000));
  } catch (error) {
    if (error instanceof ApiError && error.status === 404) return null;
    throw error;
  }
}

export async function execute(input: Command) {
  const signal = AbortSignal.timeout(30_000);
  if (input.kind === 'run') {
    const { id, action, revision } = input.task;
    const body = { revision, requestId: input.requestId };
    const run = action === 'reboot'
      ? await request<Run>(`tasks/${id}/reboot`, 'POST', { ...body, confirm: true }, signal)
      : await request<Run>(`tasks/${id}/run`, 'POST', body, signal);
    return { kind: 'run', run } as const;
  }
  if (input.kind === 'delete') {
    const { id, revision } = input.task;
    try {
      await request<void>(`tasks/${id}/delete`, 'POST', { revision }, signal);
    } catch (error) {
      if (!(error instanceof ApiError && error.status === 404)) throw error;
    }
    return { kind: 'delete', id } as const;
  }
  const { base, fields, timezone } = input.draft;
  const body = { task: definition(fields), timezone };
  if (!base) {
    const task = await request<Task>('tasks', 'POST', { ...body, requestId: input.requestId }, signal);
    return { kind: 'save', task } as const;
  }
  try {
    const task = await request<Task>(`tasks/${base.id}`, 'PUT', { ...body, revision: base.revision }, signal);
    return { kind: 'save', task } as const;
  } catch (error) {
    if (!uncertain(error) && !(error instanceof ApiError && error.status === 409)) throw error;
    // A lost response may follow a successful commit. Only a full readback
    // in the original time zone can identify that exact task and its rules.
    const task = await readTask(base.id).catch(() => null);
    if (task?.timezone === timezone && sameTask(task, body.task)) return { kind: 'save', task } as const;
    throw error;
  }
}

// Never leave script text in the polling cache when returning to the list.
export function summary(task: Task): Summary {
  const { timezone: _timezone, ...item } = task;
  if (item.action) return item;
  const { code: _code, ...script } = item;
  return script;
}
