import { useRef, useState } from 'react';
import { useMutation, useQuery } from '@tanstack/react-query';
import { Alert, Button, Group, Loader, Modal, Stack, Text } from '@mantine/core';
import { AlertTriangle, ArrowUpCircle, RefreshCw } from 'lucide-react';
import { Failure } from '../shared/Feedback';
import { startUpgrade, waitForUpgrade, type Target } from './upgrade';

export function Version({ version }: { version: string }) {
  return (
    <div style={{ overflowWrap: 'anywhere' }}>
      <Text size="sm" c="var(--muted)">当前版本</Text>
      <Text fw={750} size="xl" mt={4}>Pug {version}</Text>
    </div>
  );
}

export function UpgradeButton({ current, version, observe }: {
  current: string;
  version: string;
  observe: (target: Target) => void;
}) {
  const [opened, setOpened] = useState(false);
  const submitted = useRef(false);
  const upgrade = useMutation({ mutationFn: startUpgrade, retry: false });

  function confirm() {
    // Lock the confirmation immediately, even before React renders the loading state.
    if (!opened || submitted.current) return;
    submitted.current = true;
    upgrade.mutate(version, { onSuccess: observe });
  }

  function close() {
    if (upgrade.isPending) return;
    setOpened(false);
    submitted.current = false;
    upgrade.reset();
  }

  return (
    <>
      <Group justify="end">
        <Button leftSection={<ArrowUpCircle size={16} />} onClick={() => setOpened(true)}>立即升级</Button>
      </Group>
      <Modal opened={opened} centered title="确认升级 Pug?" onClose={close}
        closeButtonProps={{ 'aria-label': '关闭', disabled: upgrade.isPending }}>
        <Stack gap="md">
          <Text fw={600} style={{ overflowWrap: 'anywhere' }}>Pug {current} → {version}</Text>
          {upgrade.error ? <Failure error={upgrade.error} /> : (
            <>
              <Alert color="orange" icon={<AlertTriangle size={18} />}>
                升级前请运行备份任务或执行 <code>sudo pug backup</code>, 并保存备份文件.
              </Alert>
              <Text size="sm">升级时 Pug 服务会重启, 面板将短暂断开连接.</Text>
            </>
          )}
          <Group justify="end">
            <Button variant="default" onClick={close} data-autofocus disabled={upgrade.isPending}>
              {upgrade.isError ? '关闭' : '取消'}
            </Button>
            {!upgrade.isError && <Button loading={upgrade.isPending} onClick={confirm}>确认升级</Button>}
          </Group>
        </Stack>
      </Modal>
    </>
  );
}

export function UpgradeProgress({ target, version }: { target: Target; version: string }) {
  const result = useQuery({
    queryKey: ['upgrade', target.id],
    queryFn: ({ signal }) => waitForUpgrade(target, signal),
    networkMode: 'always',
    staleTime: 'static',
    gcTime: 0,
  });
  const state = result.data?.state;
  return (
    <Stack gap="md" role="status">
      <Group justify="space-between">
        <Version version={result.data?.current ?? version} />
        {state && <Button leftSection={<RefreshCw size={15} />} onClick={() => window.location.reload()}>刷新页面</Button>}
      </Group>
      {!state ? (
        <Group wrap="nowrap">
          <Loader size="sm" />
          <Text size="sm" style={{ overflowWrap: 'anywhere' }}>
            正在核对 Pug {target.version} 的升级进度. 服务重启后会自动重新连接.
          </Text>
        </Group>
      ) : state === 'succeeded' ? (
        <Alert color="green">升级成功, 请刷新页面以加载新版面板.</Alert>
      ) : state === 'failed' ? (
        <Alert color="red">
          升级失败. 请在主机上执行 <code>sudo journalctl -u pug-update.service</code> 查看详情.
        </Alert>
      ) : (
        <Alert color="orange">
          暂时无法确认升级结果, 请检查连接或查看 Pug 日志.
          <Button variant="subtle" size="compact-sm" ml="xs" loading={result.isFetching}
            onClick={() => result.refetch()}>再次查询</Button>
        </Alert>
      )}
    </Stack>
  );
}
