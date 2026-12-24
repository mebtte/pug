import { useState } from 'react';
import { useQuery } from '@tanstack/react-query';
import { Button, Group, Modal, Stack, Text } from '@mantine/core';
import { ArrowUp, ChevronRight, Folder, HardDrive } from 'lucide-react';
import { Failure, Pending } from '../../shared/Feedback';
import { browseFrom, readDirectories } from './directory';
import styles from './backup.module.css';

export function DirectoryPicker({ initial, choose, dismiss }: {
  initial: string;
  choose: (path: string) => void;
  dismiss: () => void;
}) {
  const [path, navigate] = useState(() => browseFrom(initial));
  // Discard stale host listings on navigation, retry and close.
  const query = useQuery({
    queryKey: ['backup-directories', path],
    queryFn: ({ signal }) => readDirectories(path, signal),
    networkMode: 'always',
    gcTime: 0,
  });
  const listing = query.isSuccess && !query.isFetching ? query.data : null;
  const current = listing?.path ?? path;
  return (
    <Modal opened centered title="选择保存目录" onClose={dismiss} closeButtonProps={{ 'aria-label': '关闭' }}>
      <Stack gap="sm">
        <Group gap="xs">
          <Button size="xs" variant="default" leftSection={<HardDrive size={15} />}
            disabled={current === '/'} onClick={() => navigate('/')}>根目录</Button>
          <Button size="xs" variant="default" leftSection={<ArrowUp size={15} />}
            disabled={current === '/'} onClick={() => navigate(current.slice(0, current.lastIndexOf('/')) || '/')}>上一级</Button>
        </Group>
        <code className={styles.path} aria-live="polite">{current}</code>
        <div className={styles.list} key={path}>
          {query.error ? <Failure error={query.error} retry={query.refetch} /> : !listing ? <Pending />
            : listing.directories.length === 0 ? (
              <Text ta="center" c="var(--muted)" size="sm" py="xl">暂无可浏览的子目录</Text>
            ) : listing.directories.map(name => (
              <button type="button" className={styles.row} key={name}
                onClick={() => navigate(current === '/' ? '/' + name : current + '/' + name)}>
                <Folder size={17} /><span>{name}</span><ChevronRight size={15} />
              </button>
            ))}
        </div>
        {listing?.truncated && <Text size="sm" c="var(--muted)">
          已显示 {listing.directories.length} 个子目录. 其他目录可在任务中直接输入绝对路径.
        </Text>}
        {listing && !listing.selectable && <Text size="sm" c="var(--muted)">请选择其他目录保存备份.</Text>}
        <Group justify="end" gap="xs">
          <Button variant="default" onClick={dismiss}>取消</Button>
          <Button disabled={!listing?.selectable} onClick={() => choose(current)}>选择此目录</Button>
        </Group>
      </Stack>
    </Modal>
  );
}
