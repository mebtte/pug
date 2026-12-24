import { Button, Group, Text } from '@mantine/core';
import { CalendarClock, Clock3, Plus } from 'lucide-react';
import { Failure } from '../shared/Feedback';
import { localTime } from '../shared/format';
import { limit, newRule, type Rule } from './plans';
import { RuleRow } from './RuleRow';
import type { usePreview } from './usePreview';
import styles from './plans.module.css';

function dueDate(time: number, timezone: string) {
  try {
    return new Date(time * 1000).toLocaleDateString('zh-CN',
      { timeZone: timezone, month: 'numeric', day: 'numeric', weekday: 'short' });
  } catch {
    return localTime(time, timezone).slice(0, 10) + ' UTC';
  }
}

function Upcoming({ preview }: { preview: ReturnType<typeof usePreview> }) {
  const { timezone } = preview;
  if (preview.problem) return <Text role="alert" size="sm" c="red">{preview.problem}</Text>;
  if (preview.loading) return <Text role="status" size="sm" c="var(--muted)">正在核对计划...</Text>;
  if (preview.error) return <Failure error={preview.error} retry={preview.retry} />;
  if (!preview.next.length) return (
    <Text size="sm" c="var(--muted)">{preview.enabled ? '当前时区暂无可用的运行时间' : '启用计划后显示运行时间'}</Text>
  );
  return (
    <div className={styles.next}>
      {preview.next.map(time => (
        <time key={time} dateTime={new Date(time * 1000).toISOString()} title={localTime(time, timezone)}>
          <strong>{localTime(time, timezone).slice(11, 16)}</strong>{dueDate(time, timezone)}
        </time>
      ))}
    </div>
  );
}

export function PlanEditor({ rules, edit, preview }: {
  rules: Rule[];
  edit: (rules: Rule[]) => void;
  preview: ReturnType<typeof usePreview>;
}) {
  return (
    <>
      <Group justify="space-between" gap="xs">
        <h2><CalendarClock size={18} />运行计划 <span className={styles.hint}>可选</span></h2>
        <Button variant="subtle" size="compact-sm" leftSection={<Plus size={15} />} disabled={rules.length >= limit}
          onClick={() => edit([...rules, newRule()])}>添加计划</Button>
      </Group>
      {!rules.length && (
        <div className={styles.empty}>
          <Text fw={600} size="sm">仅手动运行</Text>
          <Text size="sm" c="var(--muted)" mt={4}>添加并启用计划后, 主机会按时执行任务.</Text>
        </div>
      )}
      {rules.map((rule, i) => (
        <RuleRow key={i} rule={rule} number={i + 1} edit={next => edit(rules.with(i, next))}
          remove={() => edit(rules.toSpliced(i, 1))} />
      ))}
      {rules.length >= limit && <Text size="sm" c="var(--muted)">已达到 {limit} 条计划的上限</Text>}
      {!!rules.length && (
        <div className={styles.forecast}>
          <h3><Clock3 size={16} />接下来 3 次运行</h3>
          <div aria-live="polite"><Upcoming preview={preview} /></div>
        </div>
      )}
    </>
  );
}
