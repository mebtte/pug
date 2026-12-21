import { useMutation, useQuery } from '@tanstack/react-query';
import { Anchor, Button, Divider, Group, Stack, Text } from '@mantine/core';
import { ExternalLink, RefreshCw } from 'lucide-react';
import { ApiError, request } from '../api/client';
import type { Release } from '../api/types';
import { Failure, Pending } from '../shared/Feedback';
import shared from '../shared/shared.module.css';
import { AccountForm } from './AccountForm';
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

export default function Settings({ username, onAccountUpdated }: { username: string; onAccountUpdated: () => void }) {
  const current = useQuery({
    queryKey: ['version'],
    queryFn: ({ signal }) => request<VersionInfo>('version', 'GET', undefined, signal),
  });
  const enabled = canCheckUpdates(current.data, import.meta.env.DEV);
  // Only an explicit button press should contact the release service.
  const check = useMutation({ mutationFn: () => request<Release>('update') });

  return (
    <>
      <div className={shared.pageHeader}><h1>设置</h1></div>
      <Stack gap="lg" maw={680}>
        <AccountForm key={username} username={username} onSaved={onAccountUpdated} />
        <section className={shared.panel}>
          {current.isPending ? <Pending /> : current.error ? <Failure error={current.error} retry={current.refetch} /> : (
            <Stack gap={22}>
              <Group justify="space-between">
                <div>
                  <Text size="sm" c="var(--muted)">当前版本</Text>
                  <Text fw={750} size="xl" mt={4}>Pug {current.data.version}</Text>
                </div>
                {enabled ? (
                  <Button leftSection={<RefreshCw size={15} />} onClick={() => check.mutate()}
                    loading={check.isPending}>检查更新</Button>
                ) : <Text size="sm" c="var(--muted)">开发版已停用在线更新</Text>}
              </Group>
              {enabled && (check.error instanceof ApiError && check.error.status === 404
                ? <Text size="sm" c="var(--muted)" role="status">{check.error.message}</Text>
                : check.error && <Failure error={check.error} />)}
              {enabled && check.data && <Result release={check.data} />}
            </Stack>
          )}
        </section>
      </Stack>
    </>
  );
}
