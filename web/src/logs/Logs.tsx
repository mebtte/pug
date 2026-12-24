import { useEffect, useState } from 'react';
import { Button, Group, Pagination, Tabs } from '@mantine/core';
import { useQuery } from '@tanstack/react-query';
import { useSearchParams } from 'react-router';
import { History, RefreshCw, ScrollText } from 'lucide-react';
import { Failure, Pending } from '../shared/Feedback';
import shared from '../shared/shared.module.css';
import { defaults, readLogs, readPowerHistory, type Filters } from './api';
import { LogFilters } from './Filters';
import { PowerHistory } from './PowerHistory';
import { Records } from './Records';
import styles from './logs.module.css';

export default function Logs() {
  const [params, setParams] = useSearchParams();
  const power = params.get('tab') === 'power';
  const [filters, setFilters] = useState(defaults);
  const [page, setPage] = useState(1);
  const logs = useQuery({
    enabled: !power,
    queryKey: ['logs', page, filters],
    queryFn: ({ signal }) => readLogs(page, filters, signal),
    gcTime: 0,
  });
  const history = useQuery({
    enabled: power,
    queryKey: ['reboot-history'],
    queryFn: ({ signal }) => readPowerHistory(signal),
    gcTime: 0,
  });
  const current = power ? history : logs;
  const { data } = logs;
  const pages = data && Math.max(1, Math.ceil(data.total / data.pageSize));

  // The oldest records can expire while the last page is open.
  useEffect(() => {
    if (pages && page > pages) setPage(pages);
  }, [page, pages]);

  function change(patch: Partial<Filters>) {
    setFilters(current => ({ ...current, ...patch }));
    setPage(1);
  }

  return (
    <>
      <div className={shared.pageHeader}>
        <h1>日志</h1>
        <Button variant="default" leftSection={<RefreshCw size={15} />}
          loading={current.isFetching} onClick={() => current.refetch()}>刷新</Button>
      </div>
      <Tabs className={styles.panel} value={power ? 'power' : 'events'}
        onChange={tab => setParams(tab === 'power' ? { tab } : {})}>
        <Group justify="space-between" gap="sm" mb="md">
          <Tabs.List aria-label="日志类型">
            <Tabs.Tab value="events" leftSection={<ScrollText size={16} />}>操作和事件</Tabs.Tab>
            <Tabs.Tab value="power" leftSection={<History size={16} />}>开关机记录</Tabs.Tab>
          </Tabs.List>
          <span className={styles.muted}>{power ? '最近 30 个事件' : '保留 90 天'}</span>
        </Group>
        <Tabs.Panel value="events" className={styles.events}>
          <LogFilters filters={filters} change={change} />
          {logs.isPending && <Pending />}
          {logs.error && <Failure error={logs.error} retry={logs.refetch} />}
          {data?.total === 0 && <p role="status" className={styles.empty}>暂无符合条件的日志</p>}
          {data && data.total > 0 && <>
            <Records data={data} />
            <Group gap="xs" mt="md" justify="space-between">
              <span role="status" className={styles.muted}>共 {data.total} 条</span>
              {pages && pages > 1 && <Pagination total={pages} value={data.page}
                size="sm" siblings={0} boundaries={1} gap={4}
                getControlProps={control => ({ 'aria-label': control === 'previous' ? '上一页' : '下一页' })}
                onChange={next => { setPage(next); window.scrollTo(0, 0); }} />}
            </Group>
          </>}
        </Tabs.Panel>
        <Tabs.Panel value="power" keepMounted={false}>
          {history.isPending && <Pending />}
          {history.error && <Failure error={history.error} retry={history.refetch} />}
          {history.data && <PowerHistory data={history.data} updatedAt={history.dataUpdatedAt} />}
        </Tabs.Panel>
      </Tabs>
    </>
  );
}
