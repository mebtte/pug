import { useState } from 'react';
import { useMutation, useQuery } from '@tanstack/react-query';
import { Anchor, Button, Divider, Group, Stack, Text } from '@mantine/core';
import { ExternalLink, RefreshCw } from 'lucide-react';
import { ApiError, request } from '../api/client';
import type { Release } from '../api/types';
import { Failure, Pending } from '../shared/Feedback';
import shared from '../shared/shared.module.css';
import { AccountForm } from './AccountForm';
import { UpgradeButton, UpgradeProgress, Version } from './UpgradePanel';
import { runningUpgrade, type Target } from './upgrade';
import { canCheckUpdates, type VersionInfo } from './version';

function Result({ release }: { release: Release }) {
  const date = new Date(release.publishedAt);
  return (
    <Stack gap="sm" role="status">
      <Divider />
      <Group justify="space-between">
        <Text fw={650}>{release.available ? '发现新版本' : '当前已是最新版本'}</Text>
        <Anchor href={release.url} target="_blank" rel="noopener noreferrer" size="sm">
          {release.version} <ExternalLink size={13} />
        </Anchor>
      </Group>
      {Number.isFinite(date.getTime()) && (
        <Text size="sm" c="var(--muted)">发布时间 {date.toLocaleString('zh-CN', { hour12: false })}</Text>
      )}
      {release.notes && (
        <Text size="sm" style={{ whiteSpace: 'pre-wrap', overflowWrap: 'anywhere' }}>{release.notes}</Text>
      )}
    </Stack>
  );
}

function Updates({ info }: { info: VersionInfo }) {
  const enabled = canCheckUpdates(info, import.meta.env.DEV);
  const [submitted, observe] = useState<Target>();
  // Reopening settings resumes the host's active job without contacting GitHub.
  const active = useQuery({
    queryKey: ['running-upgrade'],
    queryFn: ({ signal }) => runningUpgrade(signal),
    enabled: enabled && !submitted,
    staleTime: 'static',
    gcTime: 0,
  });
  const check = useMutation({ mutationFn: () => request<Release>('update') });
  const target = submitted ?? active.data;
  if (enabled && target) return <UpgradeProgress version={info.version} target={target} />;

  return (
    <Stack gap={22}>
      <Group justify="space-between">
        <Version version={info.version} />
        {enabled ? (
          <Button leftSection={<RefreshCw size={15} />} onClick={() => check.mutate()}
            loading={check.isPending}>检查更新</Button>
        ) : <Text size="sm" c="var(--muted)">开发版已停用在线更新</Text>}
      </Group>
      {enabled && active.error && <Failure error={active.error} retry={active.refetch} />}
      {enabled && (check.error instanceof ApiError && check.error.status === 404
        ? <Text size="sm" c="var(--muted)" role="status">{check.error.message}</Text>
        : check.error && <Failure error={check.error} />)}
      {enabled && check.data && <Result release={check.data} />}
      {enabled && active.isSuccess && check.data?.available &&
        <UpgradeButton current={info.version} version={check.data.version} observe={observe} />}
    </Stack>
  );
}

export default function Settings({ username, onAccountUpdated }: { username: string; onAccountUpdated: () => void }) {
  const current = useQuery({
    queryKey: ['version'],
    queryFn: ({ signal }) => request<VersionInfo>('version', 'GET', undefined, signal),
  });

  return (
    <>
      <div className={shared.pageHeader}><h1>设置</h1></div>
      <Stack gap="lg">
        <AccountForm key={username} username={username} onSaved={onAccountUpdated} />
        <section className={shared.panel}>
          {current.data ? <Updates info={current.data} /> :
            current.error ? <Failure error={current.error} retry={current.refetch} /> : <Pending />}
        </section>
      </Stack>
    </>
  );
}
