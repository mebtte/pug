import { queryOptions, type QueryClient } from '@tanstack/react-query';
import { request } from '../api/client.ts';
import type { Run } from './types.ts';

export const pageSize = 20;

export function historyQuery(taskId?: number, before?: number, latest: (Run | null)[] = []) {
  // Fetch one extra row to detect the next page. Older pages stay anchored
  // to their run ID while new results refresh the first page.
  const cursor = before === undefined ? '' : `&before=${before}`;
  const path = taskId === undefined ? 'tasks/runs' : `tasks/runs?taskId=${taskId}&limit=${pageSize + 1}${cursor}`;
  // Skipped triggers can push a long-running worker off the first page.
  const running = before === undefined && latest.some(run => run?.status === 'running');
  return queryOptions({
    queryKey: ['task-runs', taskId, before === undefined ? { latest: latest.map(run => run?.id) } : { before }],
    queryFn: ({ signal }) => request<Run[]>(path, 'GET', undefined, signal),
    refetchInterval: query => running || query.state.data?.some(run => run.status === 'running') ? 2000 : false,
    gcTime: 0,
  });
}

export function clearTaskHistory(client: QueryClient, taskId: number) {
  // Cancel older polls before removing rows. Refill the overview from the
  // server so older runs of other tasks can move into the most recent 30.
  const histories = { queryKey: ['task-runs'] };
  void client.cancelQueries(histories);
  client.setQueriesData<Run[]>(histories, rows => rows?.filter(run => run.taskId !== taskId));
  client.removeQueries({
    queryKey: ['task-output'],
    predicate: query => (query.state.data as Run | undefined)?.taskId === taskId,
  });
  void client.invalidateQueries(histories);
}
