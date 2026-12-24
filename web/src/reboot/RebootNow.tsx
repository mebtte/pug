import { useRef, useState } from 'react';
import { useMutation } from '@tanstack/react-query';
import { Alert, Button, Group, Modal, Stack, Text } from '@mantine/core';
import { AlertTriangle, Power } from 'lucide-react';
import { Failure } from '../shared/Feedback';
import { rebootNow } from './now';
import { RebootProgress } from './RebootProgress';

export function RebootWarning({ immediate = false }: { immediate?: boolean }) {
  return (
    <Alert color="orange" icon={<AlertTriangle size={18} />}>
      {immediate ? '整台主机将立即重启, 正在运行的服务和连接将中断. 请先保存工作.'
        : '重启会中断主机上的服务和连接. 系统忙时跳过本次重启.'}
    </Alert>
  );
}

export function RebootNow() {
  const [opened, setOpened] = useState(false);
  const started = useRef<number | null>(null);
  const reboot = useMutation({ mutationFn: rebootNow });

  function confirm() {
    // Claim this confirmation synchronously, before the mutation renders its pending state.
    if (!opened || started.current !== null) return;
    started.current = performance.now();
    reboot.mutate();
  }

  function close() {
    if (reboot.isPending) return;
    setOpened(false);
    started.current = null;
    reboot.reset();
  }

  return (
    <>
      <Button variant="light" color="red" c="red.9" leftSection={<Power size={16} />} onClick={() => setOpened(true)}>
        立即重启
      </Button>
      {reboot.isSuccess && started.current !== null ? (
        <RebootProgress started={started.current} accepted={reboot.data === 'accepted'} dismiss={close} />
      ) : (
        <Modal opened={opened} onClose={close} centered title="确认立即重启主机?"
          closeButtonProps={{ 'aria-label': '关闭', disabled: reboot.isPending }}>
          <Stack gap="md">
            {reboot.isError ? <Failure error={reboot.error} /> : (
              <>
                <RebootWarning immediate />
                <Text size="sm">已保存的运行计划将保持原样.</Text>
              </>
            )}
            <Group justify="end">
              <Button variant="default" onClick={close} disabled={reboot.isPending} data-autofocus>
                {reboot.isError ? '关闭' : '取消'}
              </Button>
              {!reboot.isError && <Button color="red.8" loading={reboot.isPending} onClick={confirm}>确认重启</Button>}
            </Group>
          </Stack>
        </Modal>
      )}
    </>
  );
}
