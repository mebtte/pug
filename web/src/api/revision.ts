import type { QueryClient } from '@tanstack/react-query';
import { ApiError, request } from './client.ts';

type Endpoint = 'system';

// A 409 updates only the server snapshot. Each editor keeps its original draft
// until the user explicitly chooses how to reconcile the two versions.
export async function putRevision<T>(
  endpoint: Endpoint,
  change: { revision: string },
  accepts: (value: unknown) => value is T,
  signal?: AbortSignal,
) {
  try {
    const current = await request<T>(endpoint, 'PUT', change, signal);
    return { current, saved: true };
  } catch (error) {
    if (error instanceof ApiError && error.status === 409 && accepts(error.current)) {
      return { current: error.current, saved: false };
    }
    throw error;
  }
}

export function publish(client: QueryClient, endpoint: Endpoint, current: { revision: string }) {
  // In-flight focus refreshes may have read the server before this response.
  void client.cancelQueries({ queryKey: [endpoint] });
  client.setQueryData([endpoint], current);
}
