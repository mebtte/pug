import { useState } from 'react';
import { useQuery } from '@tanstack/react-query';
import { Button, Group, Text } from '@mantine/core';
import { History as HistoryIcon, RefreshCw } from 'lucide-react';
import { Failure, Pending } from '../shared/Feedback';
import shared from '../shared/shared.module.css';
import { historyQuery, pageSize } from './historyCache';
import { RunTable } from './RunTable';
import type { Run } from './types';
import styles from './table.module.css';

type Props = { timezone: string; taskId?: number; latest?: (Run | null)[]; inDialog?: boolean };

export function History({ timezone, taskId, latest, inDialog }: Props) {
  const [cursors, setCursors] = useState<number[]>([]);
  const before = cursors.at(-1);
  const history = useQuery(historyQuery(taskId, before, latest));
  const overview = taskId === undefined;
  const runs = overview ? history.data : history.data?.slice(0, pageSize);
  const more = !overview && (history.data?.length ?? 0) > pageSize;
  const next = more ? runs?.at(-1)?.id : undefined;

  return (
    <section className={`${inDialog ? styles.dialog : shared.panel} ${styles.panel}`}>
      <Group justify="space-between" gap="xs">
        {inDialog ? <Text size="sm" c="dimmed">保留 90 天</Text> : (
          <h2><HistoryIcon size={18} />{overview ? '最近运行' : '运行日志'}</h2>
        )}
        <Button variant="default" size="xs" leftSection={<RefreshCw size={14} />}
          loading={history.isFetching} onClick={() => history.refetch()}>刷新</Button>
      </Group>
      {history.isPending && <Pending />}
      {history.error && <Failure error={history.error} retry={history.refetch} />}
      {runs?.length === 0 && <p className={styles.empty}>暂无运行记录</p>}
      {!!runs?.length && <RunTable key={before} runs={runs} timezone={timezone} overview={overview} />}
      <Group justify="space-between" gap="xs" mt="sm">
        {!inDialog && <Text size="xs" c="dimmed">{overview ? '显示最近 30 条, 运行记录保留 90 天.' : '保留 90 天'}</Text>}
        {(before !== undefined || more) && (
          <Group gap="xs" ml="auto">
            <Button variant="default" size="xs" disabled={before === undefined}
              onClick={() => setCursors(cursors.slice(0, -1))}>上一页</Button>
            <Text size="xs" c="dimmed" role="status">第 {cursors.length + 1} 页</Text>
            <Button variant="default" size="xs" disabled={next === undefined}
              onClick={() => next !== undefined && setCursors([...cursors, next])}>下一页</Button>
          </Group>
        )}
      </Group>
    </section>
  );
}
