import { useEffect, useState, type FormEvent } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { Button, Group, Select, Stack, Text, TextInput } from '@mantine/core';
import { Check, Clock3, Globe2, Server } from 'lucide-react';
import { request } from '../api/client';
import type { SystemInfo, Preferences } from '../api/types';
import { Failure, Pending } from '../shared/Feedback';
import { localTime } from '../shared/format';
import shared from '../shared/shared.module.css';
import { validHostname } from './hostname';
import { edit, isStale, submission, type Draft } from './draft';
import { Conflict } from './Conflict';
import { publish } from '../api/revision';
import { update } from './update';

function Clock({ time, updatedAt, timezone }: { time: number; updatedAt: number; timezone: string }) {
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, []);
  const elapsed = Math.max(0, (now - updatedAt) / 1000);
  return (
    <Group gap={6} c="var(--muted)">
      <Clock3 size={15} /> <Text size="sm">当前时间 {localTime(time + elapsed, timezone)}</Text>
    </Group>
  );
}

function SystemForm({ data, updatedAt }: { data: SystemInfo; updatedAt: number }) {
  const client = useQueryClient();
  const [draft, setDraft] = useState<Draft | null>(null);
  const prefs = draft?.values ?? data;
  const changeSet = submission(draft, data);
  const invalid = !validHostname(prefs.hostname);
  const save = useMutation({ mutationFn: update });

  function change(value: Partial<Preferences>) {
    save.reset();
    setDraft((previous) => edit(previous, data, value));
  }

  function submit(event: FormEvent) {
    event.preventDefault();
    if (!changeSet || invalid || save.isPending) return;
    // The observer callback is scoped to this mounted form. A late response after
    // navigation or logout cannot update a new editor's cache.
    save.mutate(changeSet, {
      onSuccess({ current, saved }) {
        publish(client, 'system', current);
        if (saved) setDraft(null);
      },
    });
  }

  return (
    <form onSubmit={submit} className={shared.panel} style={{ maxWidth: 680 }}>
      <Stack gap={25}>
        <TextInput label="设备名" size="md" required withAsterisk={false} maxLength={64}
          value={prefs.hostname} onChange={(event) => change({ hostname: event.target.value })}
          leftSection={<Server size={17} />} disabled={save.isPending}
          error={invalid && '使用字母, 数字和中划线, 每段以字母或数字开头和结尾'} />
        <Stack gap={10}>
          <Select label="系统时区" size="md" searchable allowDeselect={false}
            leftSection={<Globe2 size={17} />} data={data.timezones} value={prefs.timezone}
            disabled={save.isPending} onChange={(timezone) => timezone && change({ timezone })}
            nothingFoundMessage="未找到匹配的时区" />
          <Clock time={data.time} updatedAt={updatedAt} timezone={prefs.timezone} />
        </Stack>
        {save.error && <Failure error={save.error} />}
        {draft && isStale(draft, data) && !save.isPending && (
          <Conflict draft={draft} latest={data} resolve={(next) => {
            save.reset();
            setDraft(next);
          }} />
        )}
        <Group gap="md">
          <Button type="submit" loading={save.isPending} disabled={!changeSet || invalid} miw={92}>保存</Button>
          {save.data?.saved && save.data.current.revision === data.revision && (
            <Group gap={5} role="status" c="var(--green)"><Check size={16} />已保存</Group>
          )}
        </Group>
      </Stack>
    </form>
  );
}

export default function System() {
  const system = useQuery({
    queryKey: ['system'],
    queryFn: ({ signal }) => request<SystemInfo>('system', 'GET', undefined, signal),
    gcTime: 0,
  });
  return (
    <>
      <div className={shared.pageHeader}><h1>系统</h1></div>
      {system.isPending && <Pending />}
      {system.error && <Failure error={system.error} retry={system.refetch} />}
      {system.data && <SystemForm data={system.data} updatedAt={system.dataUpdatedAt} />}
    </>
  );
}
