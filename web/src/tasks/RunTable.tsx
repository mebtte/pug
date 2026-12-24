import { Fragment, useState } from 'react';
import { useQuery } from '@tanstack/react-query';
import { Button, Loader } from '@mantine/core';
import { ChevronDown, ChevronUp } from 'lucide-react';
import { request } from '../api/client';
import { Failure } from '../shared/Feedback';
import { localTime } from '../shared/format';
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

export function RunTable({ runs, timezone, overview }: { runs: Run[]; timezone: string; overview: boolean }) {
  const [expanded, expand] = useState<number | null>(null);
  return (
    <div className={styles.scroll}>
      <table aria-label={overview ? '最近运行' : '运行日志'}>
        <thead><tr>{overview && <th>任务名称</th>}<th>开始时间</th><th>触发方式</th><th>耗时</th><th>结果</th><th>输出</th></tr></thead>
        <tbody>{runs.map(run => {
          const open = expanded === run.id;
          const Icon = open ? ChevronUp : ChevronDown;
          return (
            <Fragment key={run.id}>
              <tr>
                {overview && <td data-label="任务名称">{run.name}</td>}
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
              {open && <tr className={styles.detail}><td colSpan={overview ? 6 : 5}><Output run={run} /></td></tr>}
            </Fragment>
          );
        })}</tbody>
      </table>
    </div>
  );
}
