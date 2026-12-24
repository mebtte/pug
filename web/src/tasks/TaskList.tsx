import { ActionIcon, Group, Tooltip } from '@mantine/core';
import { List, Pencil, Trash2 } from 'lucide-react';
import { localTime } from '../shared/format';
import shared from '../shared/shared.module.css';
import { describe } from './plans';
import { RunButton } from './RunButton';
import { RunStatus } from './RunStatus';
import { presetNames, type Snapshot, type Summary } from './types';
import styles from './table.module.css';

export function TaskList({ snapshot, edit, run, remove, loading }: {
  snapshot: Snapshot;
  edit: (task: Summary) => void;
  run: (task: Summary) => void;
  remove: (task: Summary) => void;
  loading?: number;
}) {
  const { tasks, timezone } = snapshot;
  return (
    <section className={`${shared.panel} ${styles.panel}`}>
      <h2><List size={18} />任务列表</h2>
      {!tasks.length ? <p className={styles.empty}>暂无定时任务</p> : (
        <div className={styles.scroll}>
          <table aria-label="任务列表">
            <thead><tr><th>任务名称</th><th>运行计划</th><th>下次运行</th><th>最近结果</th><th>操作</th></tr></thead>
            <tbody>{tasks.map(task => {
              const enabled = task.plans.filter(p => p.enabled);
              const running = task.last?.status === 'running';
              const unavailable = !task.action && !snapshot.users.includes(task.user);
              return (
                <tr key={task.id}>
                  <td data-label="任务名称">
                    <div>
                      <button className={styles.name} disabled={!!loading} onClick={() => edit(task)}>{task.name}</button>
                      <div className={styles.muted}>{task.action ? `预设 · ${presetNames[task.action]}` : `${task.user} · ${task.interpreter}`}</div>
                    </div>
                  </td>
                  <td data-label="运行计划">
                    <div>{enabled.length ? enabled.map((p, i) => (
                      <div key={i}>{p.kind === 'cron' ? <code>{p.cron}</code> : describe(p)}</div>
                    )) : '仅手动'}</div>
                  </td>
                  <td data-label="下次运行">{task.next.length ? localTime(task.next[0], timezone).slice(0, 16) : '-'}</td>
                  <td data-label="最近结果"><RunStatus run={task.last} /></td>
                  <td data-label="操作">
                    <Group justify="end" wrap="nowrap" gap={0}>
                      <RunButton task={task} run={run} compact disabled={!!loading} unavailable={unavailable} />
                      <Tooltip label="编辑">
                        <ActionIcon variant="subtle" size="lg" color="gray" aria-label={`编辑 ${task.name}`}
                          loading={loading === task.id} disabled={!!loading} onClick={() => edit(task)}><Pencil size={16} /></ActionIcon>
                      </Tooltip>
                      <Tooltip label="删除">
                        <ActionIcon variant="subtle" size="lg" color="gray" aria-label={`删除 ${task.name}`}
                          disabled={running || !!loading} onClick={() => remove(task)}><Trash2 size={16} /></ActionIcon>
                      </Tooltip>
                    </Group>
                  </td>
                </tr>
              );
            })}</tbody>
          </table>
        </div>
      )}
    </section>
  );
}
