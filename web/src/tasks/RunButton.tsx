import { Button } from '@mantine/core';
import { Archive, Play, Power } from 'lucide-react';
import type { Summary } from './types';

export function RunButton({ task, run, disabled, unavailable, compact }: {
  task: Summary;
  run: (task: Summary) => void;
  disabled: boolean;
  unavailable?: boolean;
  compact?: boolean;
}) {
  const running = task.last?.status === 'running';
  const reboot = task.action === 'reboot';
  const backup = task.action === 'backup';
  const label = running ? '运行中' : reboot ? '立即重启' : backup ? '立即备份' : '立即运行';
  const Icon = reboot ? Power : backup ? Archive : Play;
  return (
    <Button variant={compact || reboot ? 'light' : 'default'} size={compact ? 'xs' : 'sm'} mr={compact ? 4 : 0}
      color={reboot ? 'red' : undefined} c={reboot ? 'red.9' : undefined} leftSection={<Icon size={compact ? 14 : 15} />}
      aria-label={compact ? `${label} ${task.name}` : label} title={unavailable ? '执行用户已不可用' : undefined}
      disabled={running || unavailable || disabled} onClick={() => run(task)}>
      {label}
    </Button>
  );
}
