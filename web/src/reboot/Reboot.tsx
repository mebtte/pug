import { Stack } from '@mantine/core';
import { useQuery } from '@tanstack/react-query';
import { request } from '../api/client';
import { Failure, Pending } from '../shared/Feedback';
import shared from '../shared/shared.module.css';
import { Editor } from './Editor';
import { History } from './History';
import type { Schedule } from './plans';

export default function Reboot() {
  const schedule = useQuery({
    queryKey: ['reboot'],
    queryFn: ({ signal }) => request<Schedule>('reboot', 'GET', undefined, signal),
    gcTime: 0,
  });

  return (
    <>
      <div className={shared.pageHeader}><h1>重启计划</h1></div>
      <Stack gap="lg" maw={960}>
        <section className={shared.panel}>
          {schedule.isPending && <Pending />}
          {schedule.error && <Failure error={schedule.error} retry={schedule.refetch} />}
          {schedule.data && <Editor latest={schedule.data} />}
        </section>
        <History />
      </Stack>
    </>
  );
}
