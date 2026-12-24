import { Fragment, useState } from 'react';
import { useQuery } from '@tanstack/react-query';
import { Button, Group, Loader, Text } from '@mantine/core';
import { ChevronDown, ChevronUp, History as HistoryIcon, RefreshCw } from 'lucide-react';
import { request } from '../api/client';
import { Failure, Pending } from '../shared/Feedback';
import { localTime } from '../shared/format';
import shared from '../shared/shared.module.css';
import { RunStatus } from './RunStatus';
import { presetNames, type Run } from './types';
import styles from './table.module.css';

function Output({ run }: { run: Run }) {
  const output = useQuery({
    queryKey: ['task-output', run.id],
    queryFn: ({ signal }) => request<Run & { output: string }>(`tasks/runs/${run.id}`, 'GET', undefined, signal),
    gcTime: 0,
  });
  if (output.isPending) return <Loader size="sm" aria-label="读取输出" />;
  if (output.error) return <Failure error={output.error} retry={output.refetch} />;
  const { action, user, exitCode, output: text } = output.data;
  return (
    <div className={styles.output}>
      <div className={styles.muted}>{action ? `预设 · ${presetNames[action]}` : `${user} · 退出码 ${exitCode ?? '-'}`}</div>
      <pre>{text || '暂无输出'}</pre>
    </div>
  );
}

export function History({ timezone, taskId }: { timezone: string; taskId?: number }) {
  const [expanded, expand] = useState<number | null>(null);
  const history = useQuery({
    queryKey: ['task-runs', taskId],
    queryFn: ({ signal }) => request<Run[]>(taskId ? `tasks/runs?taskId=${taskId}` : 'tasks/runs', 'GET', undefined, signal),
    refetchInterval: query => query.state.data?.some(run => run.status === 'running') ? 2000 : false,
    gcTime: 0,
  });
  return (
    <section className={`${shared.panel} ${styles.panel}`}>
      <Group justify="space-between" gap="xs">
        <h2><HistoryIcon size={18} />最近运行</h2>
        <Button variant="default" size="xs" leftSection={<RefreshCw size={14} />}
          loading={history.isFetching} onClick={() => history.refetch()}>刷新</Button>
      </Group>
      {history.isPending && <Pending />}
      {history.error && <Failure error={history.error} retry={history.refetch} />}
      {history.data?.length === 0 && <p className={styles.empty}>暂无运行记录</p>}
      {!!history.data?.length && (
        <div className={styles.scroll}>
          <table aria-label="最近运行">
            <thead><tr>{!taskId && <th>任务名称</th>}<th>开始时间</th><th>触发方式</th><th>耗时</th><th>结果</th><th>输出</th></tr></thead>
            <tbody>{history.data.map(run => {
              const open = expanded === run.id;
              const Icon = open ? ChevronUp : ChevronDown;
              return (
                <Fragment key={run.id}>
                  <tr>
                    {!taskId && <td data-label="任务名称">{run.name}</td>}
                    <td data-label="开始时间">{localTime(run.startedAt, timezone)}</td>
                    <td data-label="触发方式">{run.trigger === 'manual' ? '手动' : '定时'}</td>
                    <td data-label="耗时">{run.durationMs == null ? '-' : `${run.durationMs / 1000} 秒`}</td>
                    <td data-label="结果"><RunStatus run={run} /></td>
                    <td data-label="输出">
                      <Button variant="subtle" size="compact-sm" aria-expanded={open} rightSection={<Icon size={14} />}
                        disabled={run.status === 'running'} onClick={() => expand(open ? null : run.id)}>
                        {open ? '收起' : '查看'}
                      </Button>
                    </td>
                  </tr>
                  {open && <tr className={styles.detail}><td colSpan={taskId ? 5 : 6}><Output run={run} /></td></tr>}
                </Fragment>
              );
            })}</tbody>
          </table>
        </div>
      )}
      <Text mt="sm" size="xs" c="dimmed">
        {taskId ? '当前任务保留最近 100 条记录.' : '显示最近 30 条, 每个任务保留 100 条.'}
      </Text>
    </section>
  );
}
