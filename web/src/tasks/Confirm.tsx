import { useRef } from 'react';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import { Alert, Button, Group, Modal, Stack, Text } from '@mantine/core';
import { RebootWarning } from '../reboot/RebootNow';
import { RebootProgress } from '../reboot/RebootProgress';
import { Failure } from '../shared/Feedback';
import { execute, uncertain, type Command } from './api';
import { definition } from './form';
import { describe } from './plans';
import { RootWarning } from './RootWarning';
import { RunLookup } from './RunLookup';
import { interpreters, presetNames } from './types';

const titles = { save: '确认保存任务', delete: '删除任务?', run: '立即运行?' };
const labels = { save: '确认保存', delete: '确认删除', run: '确认运行' };

function Details({ command }: { command: Command }) {
  const task = command.kind === 'save' ? definition(command.draft.fields) : command.task;
  const active = task.plans.filter(plan => plan.enabled);
  const immediate = command.kind === 'run';
  return (
    <Stack gap="xs" style={{ overflowWrap: 'anywhere' }}>
      <Text fw={600}>{task.name}</Text>
      {command.kind === 'delete' ? (
        <Text size="sm">
          将永久删除{task.action ? `"${presetNames[task.action]}"预设任务` : '任务脚本'}和全部运行计划, 同时清除该任务的所有运行记录和输出.
          {task.action === 'backup' && ' 已生成的备份文件会保留.'}
        </Text>
      ) : task.action === 'backup' ? (
        <>
          <Text size="sm">{immediate ? '将立即在线备份 Pug.' : '预设 · 备份 Pug'}</Text>
          <Text size="sm">保存目录 <code style={{ whiteSpace: 'pre-wrap' }}>{task.directory}</code></Text>
          <Text size="sm">文件名 <code style={{ whiteSpace: 'pre-wrap' }}>{task.filename || '按任务标识自动命名'}</code></Text>
          <Text size="sm">备份成功后将覆盖此目录中的同名文件.</Text>
        </>
      ) : task.action === 'reboot' ? (
        <>
          {!immediate && <Text size="sm">预设 · 重启主机</Text>}
          {(immediate || active.length > 0) && <RebootWarning immediate={immediate} />}
        </>
      ) : (
        <>
          <Text size="sm">以 {task.user} 运行 {interpreters[task.interpreter]}, 超时 {task.timeout} 分钟.</Text>
          <RootWarning user={task.user} />
          {immediate && <Text size="sm">将立即执行已保存的脚本.</Text>}
        </>
      )}
      {command.kind === 'save' && (active.length ? (
        <>
          <Text size="sm">以下计划按主机时间执行</Text>
          <Stack gap={4} mah={240} style={{ overflowY: 'auto' }}>
            {active.map((plan, i) => <Text size="sm" key={i}>{describe(plan)}</Text>)}
          </Stack>
        </>
      ) : <Text size="sm">保存后仅手动运行.</Text>)}
    </Stack>
  );
}

export function Confirm({ command, timezone, dismiss, done }: {
  command: Command;
  timezone: string;
  dismiss: () => void;
  done: (result: Awaited<ReturnType<typeof execute>>) => void;
}) {
  const client = useQueryClient();
  const started = useRef<number | null>(null);
  const mutation = useMutation({ mutationFn: execute, retry: false });
  const retry = mutation.isError && uncertain(mutation.error);
  const reboot = command.kind === 'run' && command.task.action === 'reboot';
  const backup = command.kind === 'run' && command.task.action === 'backup';

  // Once submission is uncertain, the only follow-up action for a run is a read.
  if (command.kind === 'run' && (retry || (reboot && mutation.isSuccess))) {
    const run = mutation.data?.kind === 'run' ? mutation.data.run : undefined;
    const lookup = <RunLookup command={command} timezone={timezone} dismiss={dismiss} initial={run} />;
    if (reboot && started.current !== null && (!run || run.status === 'success' || run.status === 'running')) {
      return <RebootProgress started={started.current} accepted={run?.status === 'success'}
        dismiss={dismiss} fallback={lookup} />;
    }
    return lookup;
  }

  function submit() {
    if (started.current !== null) return;
    started.current = performance.now();
    mutation.mutate(command, {
      onSuccess: reboot ? undefined : done,
      onSettled(_, error) {
        if (!error && !reboot) return;
        if (command.kind !== 'run') started.current = null;
        void client.invalidateQueries({ queryKey: ['tasks'] });
        void client.invalidateQueries({ queryKey: ['task-runs'] });
      },
    });
  }

  return (
    <Modal opened centered title={reboot ? '确认立即重启主机?' : backup ? '立即备份?' : titles[command.kind]}
      onClose={() => { if (!mutation.isPending) dismiss(); }}
      closeButtonProps={{ 'aria-label': '关闭', disabled: mutation.isPending }}>
      <Stack gap="md">
        <Details command={command} />
        {retry ? (
          <Alert color="orange" role="alert">提交结果待确认. 可使用同一请求重试, 或关闭后核对任务和运行记录.</Alert>
        ) : mutation.error && <Failure error={mutation.error} />}
        <Group justify="end">
          <Button variant="default" onClick={dismiss} data-autofocus disabled={mutation.isPending}>
            {mutation.isError ? '关闭' : '取消'}
          </Button>
          {(!mutation.isError || retry) && (
            <Button loading={mutation.isPending} color={command.kind === 'delete' || reboot ? 'red.8' : undefined}
              onClick={submit}>{retry ? '重试' : reboot ? '确认重启' : backup ? '确认备份' : labels[command.kind]}</Button>
          )}
        </Group>
      </Stack>
    </Modal>
  );
}

export function Discard({ stay, leave }: { stay: () => void; leave: () => void }) {
  return (
    <Modal opened centered onClose={stay} title="放弃本次修改?" closeButtonProps={{ 'aria-label': '关闭' }}>
      <Stack gap="md">
        <Text size="sm">放弃后将丢弃当前任务的草稿.</Text>
        <Group justify="end">
          <Button variant="default" data-autofocus onClick={stay}>继续编辑</Button>
          <Button onClick={leave}>放弃修改</Button>
        </Group>
      </Stack>
    </Modal>
  );
}
