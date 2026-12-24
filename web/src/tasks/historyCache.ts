import type { QueryClient } from '@tanstack/react-query';
import type { Run } from './types.ts';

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
