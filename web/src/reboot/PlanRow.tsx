import { ActionIcon, Switch, TextInput } from '@mantine/core';
import { Trash2 } from 'lucide-react';
import { newPlan, toggleDay, weekdays, type Plan } from './plans';
import styles from './reboot.module.css';

export function PlanRow({ plan, number, disabled, onEdit, remove }: {
  plan: Plan;
  number: number;
  disabled: boolean;
  onEdit: (plan: Plan) => void;
  remove: () => void;
}) {
  const all = plan.days.length === 7;
  return (
    <div className={styles.row} role="group" aria-label={`计划 ${number}`}>
      <Switch size="md" checked={plan.enabled} aria-label={`启用计划 ${number}`}
        disabled={disabled} onChange={(event) => onEdit({ ...plan, enabled: event.currentTarget.checked })} />
      <TextInput type="time" lang="zh-CN" step={60} value={plan.time} aria-label={`重启时间 ${number}`}
        disabled={disabled} onChange={(event) => onEdit({ ...plan, time: event.currentTarget.value })} />
      <div className={styles.days}>
        <button type="button" disabled={disabled} aria-pressed={all}
          onClick={() => onEdit({ ...plan, days: all ? [] : newPlan().days })}>每天</button>
        {weekdays.map((label, i) => (
          <button key={label} type="button" disabled={disabled} aria-pressed={plan.days.includes(i + 1)}
            onClick={() => onEdit({ ...plan, days: toggleDay(plan.days, i + 1) })}>{label}</button>
        ))}
      </div>
      <ActionIcon variant="subtle" color="gray" size="lg" disabled={disabled}
        aria-label={`删除计划 ${number}`} title="删除计划" onClick={remove}>
        <Trash2 size={17} />
      </ActionIcon>
    </div>
  );
}
