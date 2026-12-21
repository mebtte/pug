import { useQuery } from '@tanstack/react-query';
import { Button, Group } from '@mantine/core';
import { History as HistoryIcon, Power, PowerOff, RefreshCw } from 'lucide-react';
import { request } from '../api/client';
import { Failure, Pending } from '../shared/Feedback';
import { localTime } from '../shared/format';
import shared from '../shared/shared.module.css';
import styles from './reboot.module.css';

type HistoryData = { timezone: string; records: Array<{ kind: 'boot' | 'shutdown'; time: number }> };

export function History() {
  const history = useQuery({
    queryKey: ['reboot-history'],
    queryFn: ({ signal }) => request<HistoryData>('reboot/history', 'GET', undefined, signal),
    gcTime: 0,
  });
  return (
    <section className={shared.panel}>
      <Group justify="space-between" gap="sm" mb="md">
        <h2 className={styles.heading}>
          <HistoryIcon size={18} />开关机记录 <span>{history.data?.timezone}</span>
        </h2>
        <Button size="xs" variant="default" leftSection={<RefreshCw size={14} />}
          loading={history.isFetching} onClick={() => history.refetch()}>刷新</Button>
      </Group>
      {history.isPending && <Pending />}
      {history.error && <Failure error={history.error} />}
      {history.data && (history.data.records.length ? (
        <ol className={styles.history}>
          {history.data.records.toSorted((a, b) => b.time - a.time).map(({ time, kind }, index) => (
            <li key={index}>
              {kind === 'boot' ? <span data-enabled><Power size={14} />开机</span>
                : <span><PowerOff size={14} />关机</span>}
              <time>{localTime(time, history.data.timezone)}</time>
            </li>
          ))}
        </ol>
      ) : <p className={styles.empty}>暂无开关机记录</p>)}
    </section>
  );
}
