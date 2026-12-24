import { useQuery } from '@tanstack/react-query';
import { Box, Button, Group, Menu, Stack } from '@mantine/core';
import { useLocalStorage } from '@mantine/hooks';
import { Archive, ChevronDown, List, Power, SquareTerminal } from 'lucide-react';
import { request } from '../api/client';
import { Failure, Pending } from '../shared/Feedback';
import { basePath } from '../shared/path';
import shared from '../shared/shared.module.css';
import { Confirm, Discard } from './Confirm';
import { Editor } from './Editor';
import { History } from './History';
import { taskOrderPreference, type TaskOrder } from './rows';
import { TaskList } from './TaskList';
import { useWorkspace } from './useWorkspace';
import { presetNames, type Snapshot } from './types';
import styles from './tasks.module.css';

function Workspace({ snapshot }: { snapshot: Snapshot }) {
  const [order, setOrder] = useLocalStorage<TaskOrder>(taskOrderPreference(basePath()));
  const { command, ask, done, draft, setDraft, go, leaving, setLeaving, load, select, refresh, save, run, remove }
    = useWorkspace(snapshot);
  const taskId = draft?.base?.id;
  const latest = taskId ? snapshot.tasks.filter(t => t.id === taskId) : snapshot.tasks;
  return (
    <>
      <div className={`${shared.pageHeader} ${styles.header}`}>
        <h1>定时任务</h1>
        <Group gap="xs">
          {draft && (
            <Button variant="default" leftSection={<List size={16} />} onClick={() => go('list')}
              disabled={load.isPending}>任务列表</Button>
          )}
          {(!draft || taskId) && (
            <Menu position="bottom-end" width={168} shadow="md">
              <Menu.Target>
                <Button rightSection={<ChevronDown size={16} />} disabled={load.isPending}>新建任务</Button>
              </Menu.Target>
              <Menu.Dropdown>
                <Menu.Item leftSection={<Archive size={16} />} onClick={() => go('backup')}>{presetNames.backup}</Menu.Item>
                <Menu.Item leftSection={<Power size={16} />} onClick={() => go('reboot')}>{presetNames.reboot}</Menu.Item>
                <Menu.Item leftSection={<SquareTerminal size={16} />} onClick={() => go('new')}>自定义脚本</Menu.Item>
              </Menu.Dropdown>
            </Menu>
          )}
        </Group>
      </div>
      <Stack gap="lg">
        {load.error && <Failure error={load.error} />}
        {draft ? (
          <Editor draft={draft} setDraft={setDraft} snapshot={snapshot}
            save={save} run={run} refresh={refresh} loading={load.isPending}
            cancel={() => go(draft.base ? 'restore' : 'list')} />
        ) : (
          <TaskList snapshot={snapshot} order={order} setOrder={setOrder} edit={select} run={run}
            remove={remove} loading={load.isPending ? load.variables : undefined} />
        )}
        {(!draft || taskId) && (
          <History key={taskId} timezone={snapshot.timezone} taskId={taskId} latest={latest.map(t => t.last)} />
        )}
      </Stack>
      {command && <Confirm command={command} timezone={snapshot.timezone} dismiss={() => ask(null)} done={done} />}
      {leaving && <Discard stay={() => setLeaving(null)} leave={() => go(leaving, true)} />}
    </>
  );
}

export default function Tasks() {
  const index = useQuery({
    queryKey: ['tasks'],
    queryFn: ({ signal }) => request<Snapshot>('tasks', 'GET', undefined, signal),
    gcTime: 0,
    refetchInterval: ({ state }) => {
      const data = state.data;
      if (!data || state.error) return false;
      if (data.tasks.some(t => t.last?.status === 'running')) return 2000;
      const next = data.tasks.flatMap(t => t.next.slice(0, 1));
      return next.length ? Math.min(60000, Math.max(2000, (Math.min(...next) - data.time + 1) * 1000)) : false;
    },
  });
  return (
    <Box maw={1060} className={styles.page}>
      {index.isPending && <Pending />}
      {index.error && <Failure error={index.error} retry={index.refetch} />}
      {index.data && <Workspace snapshot={index.data} />}
    </Box>
  );
}
