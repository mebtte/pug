import { Alert, Button, Group, Stack, Text } from '@mantine/core';
import { AlertTriangle } from 'lucide-react';
import type { SystemInfo } from '../api/types';
import { fields, overlaps, rebase, type Draft } from './draft';

const labels = { hostname: '设备名', timezone: '系统时区' };

export function Conflict({ draft, latest, resolve }: {
  draft: Draft;
  latest: SystemInfo;
  resolve: (result: Draft | null) => void;
}) {
  const collisions = fields.filter((field) => overlaps(draft, latest, field));

  return (
    <Alert color="orange" icon={<AlertTriangle size={18} />} title="服务器设置已更新">
      <Stack gap="sm">
        <Text size="sm">请对照服务器最新值, 选择如何处理当前草稿.</Text>
        <div>
          {fields.map((field) => (
            <Text key={field} size="sm">{labels[field]} <b>{latest[field]}</b></Text>
          ))}
        </div>
        {collisions.map((field) => (
          <Text key={field} size="sm" fw={600}>
            {labels[field]}存在冲突. 保留后再保存会将 {latest[field]} 改为 {draft.values[field] || '(空)'}.
          </Text>
        ))}
        <Text size="sm">加载最新值会放弃草稿. 保留我的修改会合并其他字段的最新值, 需再次保存.</Text>
        <Group gap="xs">
          <Button type="button" size="xs" variant="default" onClick={() => resolve(null)}>
            加载最新值
          </Button>
          <Button type="button" size="xs" variant="light" onClick={() => resolve(rebase(draft, latest))}>
            保留我的修改
          </Button>
        </Group>
      </Stack>
    </Alert>
  );
}
