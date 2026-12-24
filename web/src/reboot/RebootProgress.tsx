import { useEffect, useState, type ReactNode } from 'react';
import { useQueryClient } from '@tanstack/react-query';
import { Button, Group, Loader, Modal, Stack, Text } from '@mantine/core';
import { watchReboot } from './now';

export function RebootProgress({ started, accepted, dismiss, fallback }: {
  started: number;
  accepted: boolean;
  dismiss: () => void;
  fallback?: ReactNode;
}) {
  const client = useQueryClient();
  const [recovered, setRecovered] = useState<boolean | null>(null);
  const waiting = recovered === null;
  useEffect(() => watchReboot(started, restarted => {
    setRecovered(restarted);
    // A reboot can interrupt the POST. Refresh the host and execution records in place.
    for (const key of ['system', 'reboot-history', 'tasks', 'task-runs']) {
      void client.invalidateQueries({ queryKey: [key] });
    }
  }), [client, started]);

  if (recovered === false && fallback) return fallback;
  return (
    <Modal opened centered title={waiting ? '正在重启主机' : '立即重启'}
      onClose={() => { if (!waiting) dismiss(); }} closeButtonProps={{ 'aria-label': '关闭', disabled: waiting }}>
      {waiting ? (
        <Group wrap="nowrap" role="status">
          <Loader size="sm" />
          <Text size="sm">
            {accepted ? '重启请求已提交.' : '连接中断, 正在核对重启结果.'}
            {' '}主机恢复连接后将自动刷新.
          </Text>
        </Group>
      ) : (
        <Stack gap="md">
          <Text size="sm" role="status">
            {recovered ? '主机已重新启动.' : '暂时无法确认重启结果, 请检查主机连接, 并在"日志"页查看"开关机记录".'}
          </Text>
          <Group justify="end"><Button variant="default" onClick={dismiss}>知道了</Button></Group>
        </Stack>
      )}
    </Modal>
  );
}
