import { ActionIcon, NativeSelect, Switch, TextInput } from '@mantine/core';
import { Trash2 } from 'lucide-react';
import { changeKind, dayOrder, intervals, pad, toggle, weekdays, type Rule } from './plans';
import { frequencies } from './types';
import styles from './plans.module.css';

const kinds = Object.entries(frequencies).map(([value, label]) => ({ value, label }));
const steps = intervals.map(n => ({ value: String(n), label: `${n} 分钟` }));
const months = Array.from({ length: 31 }, (_, i) => ({ value: String(i + 1), label: `每月 ${i + 1} 日` }));
const minutes = Array.from({ length: 60 }, (_, n) => ({ value: pad(n), label: `第 ${pad(n)} 分` }));

export function RuleRow({ rule, number, edit, remove }: {
  rule: Rule;
  number: number;
  edit: (rule: Rule) => void;
  remove: () => void;
}) {
  const label = `计划 ${number}`;
  const { kind, enabled, days } = rule;
  return (
    <div className={styles.rule} role="group" aria-label={`运行${label}`} data-enabled={enabled}>
      <div className={styles.params}>
        <NativeSelect aria-label={`${label} 频率`} value={kind} data={kinds}
          onChange={event => edit(changeKind(rule, event.currentTarget.value as Rule['kind']))} />
        {kind === 'step' ? (
          <NativeSelect aria-label={`${label} 分钟间隔`} value={String(rule.interval)} data={steps}
            onChange={event => edit({ ...rule, interval: Number(event.currentTarget.value) })} />
        ) : kind === 'hour' ? (
          <NativeSelect aria-label={`${label} 分钟`} value={rule.time.slice(-2)} data={minutes}
            onChange={event => edit({ ...rule, time: '00:' + event.currentTarget.value })} />
        ) : kind === 'cron' ? <span className={styles.hint}>分 时 日 月 星期</span> : (
          <TextInput aria-label={`${label} 运行时间`} type="time" lang="zh-CN" step={60} value={rule.time}
            onChange={event => edit({ ...rule, time: event.currentTarget.value })} />
        )}
        <ActionIcon variant="subtle" color="gray" size="lg" aria-label={`删除${label}`} title={`删除${label}`}
          onClick={remove}><Trash2 size={16} /></ActionIcon>
        <Switch size="md" aria-label={`启用${label}`} checked={enabled}
          onChange={event => edit({ ...rule, enabled: event.currentTarget.checked })} />
      </div>
      {kind === 'month' && (
        <NativeSelect aria-label={`${label} 日期`} value={String(rule.day)} data={months}
          onChange={event => edit({ ...rule, day: Number(event.currentTarget.value) })} />
      )}
      {kind === 'week' && (
        <div role="group" aria-label={`${label} 重复日期`} className={styles.days}>
          {dayOrder.map(day => (
            <button key={day} type="button" aria-pressed={days.includes(day)}
              onClick={() => edit({ ...rule, days: toggle(days, day) })}>{weekdays[day]}</button>
          ))}
        </div>
      )}
      {kind === 'cron' && (
        <TextInput className={styles.cron} aria-label={`${label} Cron 表达式`} placeholder="0 3 * * 1-5"
          spellCheck={false} autoComplete="off" autoCapitalize="none" value={rule.cron}
          onChange={event => edit({ ...rule, cron: event.currentTarget.value })} />
      )}
    </div>
  );
}
