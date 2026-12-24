import { useState } from 'react';
import { ActionIcon, Group, Modal, NativeSelect, Tooltip } from '@mantine/core';
import { ArrowDown, ArrowUp, ArrowUpDown, History as HistoryIcon, List, Pencil, Trash2 } from 'lucide-react';
import shared from '../shared/shared.module.css';
import { History } from './History';
import { describe } from './plans';
import { taskOrders, taskRows, type TaskOrder } from './rows';
import { RunButton } from './RunButton';
import { RunStatus } from './RunStatus';
import { presetNames, type Snapshot, type Summary } from './types';
import styles from './table.module.css';

const sortActions = {
  none: { Icon: ArrowUpDown, next: 'ascending', title: '按下次运行的时分升序排列' },
  ascending: { Icon: ArrowUp, next: 'descending', title: '按下次运行的时分降序排列' },
  descending: { Icon: ArrowDown, next: 'none', title: '恢复默认排序' },
} as const;

export function TaskList({ snapshot, order, setOrder, edit, run, remove, loading }: {
  snapshot: Snapshot;
  order: TaskOrder;
  setOrder: (order: TaskOrder) => void;
  edit: (task: Summary) => void;
  run: (task: Summary) => void;
  remove: (task: Summary) => void;
  loading?: number;
}) {
  const [historyId, setHistoryId] = useState<number | null>(null);
  const selected = snapshot.tasks.find(task => task.id === historyId);
  const rows = taskRows(snapshot, order);
  const { Icon, next: nextOrder, title } = sortActions[order];
  return (
    <section className={`${shared.panel} ${styles.panel}`}>
      <Group justify="space-between" gap="xs">
        <h2><List size={18} />任务列表</h2>
        {!!rows.length && (
          <NativeSelect className={styles.mobileSort} size="xs" aria-label="任务排序" title="按下次运行的时分排序"
            data={taskOrders} value={order} onChange={event => setOrder(event.currentTarget.value as TaskOrder)} />
        )}
      </Group>
      {!rows.length ? <p className={styles.empty}>暂无定时任务</p> : (
        <div className={styles.scroll}>
          <table aria-label="任务列表">
            <thead><tr>
              <th>任务名称</th>
              <th aria-sort={order}>
                <button type="button" className={styles.sort} title={title} onClick={() => setOrder(nextOrder)}>
                  运行计划<Icon size={14} aria-hidden />
                </button>
              </th>
              <th>下次运行</th><th>最近结果</th><th>操作</th>
            </tr></thead>
            <tbody>{rows.map(({ task, next }) => {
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
                  <td data-label="下次运行">{next || '-'}</td>
                  <td data-label="最近结果"><RunStatus run={task.last} /></td>
                  <td data-label="操作">
                    <Group justify="end" wrap="nowrap" gap={0}>
                      <RunButton task={task} run={run} compact disabled={!!loading} unavailable={unavailable} />
                      <Tooltip label="运行日志">
                        <ActionIcon variant="subtle" size="lg" color="gray" aria-label={`运行日志 ${task.name}`}
                          aria-haspopup="dialog" disabled={!!loading} onClick={() => setHistoryId(task.id)}>
                          <HistoryIcon size={16} />
                        </ActionIcon>
                      </Tooltip>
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
      <Modal opened={!!selected} centered size="xl" onClose={() => setHistoryId(null)}
        title={<strong className={styles.title}>运行日志 · {selected?.name}</strong>}
        closeButtonProps={{ 'aria-label': '关闭' }}>
        {selected && <History key={selected.id} inDialog timezone={snapshot.timezone}
          taskId={selected.id} latest={[selected.last]} />}
      </Modal>
    </section>
  );
}
