import { useState } from 'react';
import { Button, Stack, Text, TextInput } from '@mantine/core';
import { FolderOpen } from 'lucide-react';
import { DirectoryPicker } from './DirectoryPicker';
import { archiveSuffix, filenameStem } from './filename';
import styles from './backup.module.css';

type Location = { directory: string; filename?: string };

export function Backup({ directory, filename = '', change }: Location & { change: (value: Partial<Location>) => void }) {
  const [open, setOpen] = useState(false);
  return (
    <Stack gap="xs">
      <div className={styles.field}>
        <TextInput label="保存目录" autoComplete="off" autoCapitalize="none" spellCheck={false}
          placeholder="/var/backups" value={directory} onChange={event => change({ directory: event.currentTarget.value })} />
        <Button variant="default" leftSection={<FolderOpen size={16} />} onClick={() => setOpen(true)}>浏览</Button>
      </div>
      <Text size="sm" c="var(--muted)">请选择服务器上的已有目录. 使用挂载盘时, 建议选择盘内的专用子目录.</Text>
      <TextInput label="文件名" autoComplete="off" autoCapitalize="none" spellCheck={false}
        placeholder="留空自动命名" value={filenameStem(filename)} aria-description={`文件后缀固定为 ${archiveSuffix}`}
        rightSectionWidth={70} rightSectionPointerEvents="none"
        rightSection={<span aria-hidden="true" className={styles.suffix}>{archiveSuffix}</span>}
        onChange={event => change({ filename: filenameStem(event.currentTarget.value) })} />
      <Text size="sm" c="var(--muted)">每次备份成功后覆盖同名文件, 仅 root 可读.</Text>
      {open && <DirectoryPicker initial={directory} dismiss={() => setOpen(false)}
        choose={path => { change({ directory: path }); setOpen(false); }} />}
    </Stack>
  );
}
