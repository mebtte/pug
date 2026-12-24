import { useState } from 'react';
import { Button, Group, NumberInput, Switch } from '@mantine/core';
import { localTime } from '../shared/format';
import { validMinutes } from './form';
import type { Command, Reconnect } from './types';
import styles from './wifi.module.css';

type Draft = { enabled: boolean; minutes: number | string };

export function ReconnectSettings({ value, timezone, disabled, saving, submit }: {
  value: Reconnect;
  timezone: string;
  disabled: boolean;
  saving: boolean;
  submit: (command: Command) => Promise<boolean>;
}) {
  const [draft, setDraft] = useState<Draft | null>(null);
  const { enabled, minutes } = draft ?? value;
  const changed = enabled !== value.enabled || minutes !== value.minutes;

  function change(next: Draft) {
    setDraft(next.enabled === value.enabled && next.minutes === value.minutes ? null : next);
  }

  async function save() {
    if (validMinutes(minutes) && await submit({ action: 'reconnect', enabled, minutes })) setDraft(null);
  }

  return (
    <div>
      <Group justify="space-between" gap="sm">
        <Switch label="Pug 断线自动重连" checked={enabled} disabled={disabled}
          onChange={e => change({ enabled: e.currentTarget.checked, minutes: value.minutes })} />
        <Group gap="xs">
          {enabled && <Group gap={6} wrap="nowrap">
            每
            <NumberInput value={minutes} disabled={disabled} onChange={minutes => change({ minutes, enabled })}
              min={1} max={60} clampBehavior="none" allowDecimal={false} allowNegative={false}
              size="xs" w={76} aria-label="检查间隔 (分钟)" error={!validMinutes(minutes)} />
            分钟检查一次
          </Group>}
          {changed && <>
            <Button variant="default" size="xs" disabled={disabled} onClick={() => setDraft(null)}>取消</Button>
            <Button size="xs" disabled={disabled || !validMinutes(minutes)} loading={saving} onClick={save}>保存</Button>
          </>}
        </Group>
      </Group>
      <p className={styles.hint}>
        {enabled && !validMinutes(minutes) ? '请输入 1 至 60 分钟的整数.' :
          value.paused && value.enabled ? 'Pug 自动重连已暂停, 手动连接成功后恢复.' :
            '若系统自动连接失败, Pug 会定时尝试重连上次使用的网络. 仅适用于已开启系统自动连接的网络. 手动断开或关闭 Wi-Fi 后暂停, 手动连接成功后恢复.'}
      </p>
      {value.enabled && (
        <div className={styles.checks}>
          {value.lastCheck && <span>上次检查 {localTime(value.lastCheck, timezone)}</span>}
          {value.lastAttempt && <span>上次重连 {localTime(value.lastAttempt, timezone)}</span>}
          {value.result && <span>{value.result}</span>}
        </div>
      )}
    </div>
  );
}
