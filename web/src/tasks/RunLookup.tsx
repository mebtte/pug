import { useMutation, useQueryClient } from '@tanstack/react-query';
import { Alert, Button, Group, Modal, Stack, Text } from '@mantine/core';
import { Failure } from '../shared/Feedback';
import { localTime } from '../shared/format';
import { lookupRun, type Command } from './api';
import { RunStatus } from './RunStatus';
import type { Run } from './types';

export function RunLookup({ command, timezone, dismiss, initial }: {
  command: Extract<Command, { kind: 'run' }>;
  initial?: Run;
  timezone: string;
  dismiss: () => void;
}) {
  const client = useQueryClient();
  const lookup = useMutation({
    mutationFn: lookupRun,
    onSuccess() {
      // The original request may be older than the task's current last run.
      void client.invalidateQueries({ queryKey: ['tasks'] });
      void client.invalidateQueries({ queryKey: ['task-runs'] });
    },
  });
  const run = lookup.isIdle ? initial : lookup.data;
  const reboot = command.task.action === 'reboot';

  return (
    <Modal opened centered title="本次运行结果" onClose={dismiss} closeButtonProps={{ 'aria-label': '关闭' }}>
      <Stack gap="md">
        <Text fw={600} style={{ overflowWrap: 'anywhere' }}>{command.task.name}</Text>
        {run ? (
          <Stack gap="xs" role="status">
            <Group gap="xs">
              <RunStatus run={run} />
              {run.exitCode != null && <Text size="sm">退出码 {run.exitCode}</Text>}
            </Group>
            <Text size="sm">开始时间 {localTime(run.startedAt, timezone)}</Text>
            {reboot && <Text size="sm">{run.status === 'success'
              ? '系统已受理重启请求. 请在"日志"页的"开关机记录"中核对.'
              : run.output || '请在最近运行中查看本次重启的详细结果.'}</Text>}
            {command.task.action === 'backup' && <Text size="sm" style={{ overflowWrap: 'anywhere' }}>
              {run.output || '请在最近运行中查看本次备份的详细结果.'}
            </Text>}
          </Stack>
        ) : lookup.isPending ? (
          <Text size="sm" role="status">正在查询本次运行记录...</Text>
        ) : lookup.error ? <Failure error={lookup.error} /> : (
          <Alert color="orange" role="alert">
            {reboot ? '暂时无法确认重启结果. 请检查主机连接并查询本次运行记录.' : run === null
              ? '暂未查到本次运行记录. 任务可能已执行, 请稍后再查, 或核对执行结果后再决定是否重新运行.'
              : '暂时无法确认任务是否已启动. 请查询本次运行记录.'}
          </Alert>
        )}
        <Group justify="end" gap="xs">
          <Button variant="default" onClick={dismiss} data-autofocus>关闭</Button>
          {(!run || run.status === 'running') && (
            <Button loading={lookup.isPending} onClick={() => lookup.mutate(command)}>查询执行结果</Button>
          )}
        </Group>
      </Stack>
    </Modal>
  );
}
