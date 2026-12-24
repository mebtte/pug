import { useEffect, useState } from 'react';
import { Button, Group, Modal, Pagination, Select } from '@mantine/core';
import { useQuery } from '@tanstack/react-query';
import { History as Clock } from 'lucide-react';
import { Failure, Pending } from '../shared/Feedback';
import { localTime } from '../shared/format';
import { historyQuery, pageSize } from './api';
import styles from './network.module.css';
import table from './history.module.css';

const events = { connected: '已连接', disconnected: '已断开', failed: '连接失败' };

export function History({ names, timezone }: { names: string[]; timezone: string }) {
  const [opened, setOpened] = useState(false);
  const [name, select] = useState('');
  const [page, setPage] = useState(1);
  const history = useQuery(historyQuery(opened, names, page, name));
  const { data } = history;
  const pages = data && Math.max(1, Math.ceil(data.total / pageSize));
  // A new page may become the last one as records age out.
  useEffect(() => {
    if (pages && page > pages) setPage(pages);
  }, [page, pages]);

  if (!opened && !names.length && !name && !data?.total && !history.error) return null;
  const choices = [...new Set([...names, ...(data?.names ?? []), name])].filter(Boolean);
  return (
    <>
      <Button variant="default" leftSection={<Clock size={16} />} aria-haspopup="dialog"
        onClick={() => setOpened(true)}>Wi-Fi 连接记录</Button>
      <Modal opened={opened} onClose={() => setOpened(false)} centered size="xl"
        title={<strong>Wi-Fi 连接记录</strong>} closeButtonProps={{ 'aria-label': '关闭' }}
        classNames={{ body: table.body }}>
        <Group justify="space-between" gap="sm">
          <span className={styles.meta}>最近 30 天</span>
          <Select aria-label="按网卡筛选" placeholder="全部网卡" w={168} maw="100%" clearable
            clearButtonProps={{ 'aria-label': '查看全部网卡', 'aria-hidden': false, tabIndex: 0 }} data={choices}
            value={name || null} onChange={value => { select(value || ''); setPage(1); }} />
        </Group>
        {history.isPending && <Pending />}
        {history.error && <Failure error={history.error} retry={history.refetch} />}
        {data?.total === 0 && <p className={styles.empty}>暂无连接记录</p>}
        {data && data.total > 0 && <>
          <div className={table.scroll}>
            <table aria-label="Wi-Fi 连接记录">
              <thead><tr><th>时间</th><th>网卡</th><th>网络名称</th><th>事件</th><th>原因</th></tr></thead>
              <tbody>{data.items.map(item => (
                <tr key={item.id}>
                  <td data-label="时间">{localTime(item.time, timezone)}</td>
                  <td data-label="网卡">{item.name}</td>
                  <td data-label="网络名称"><bdi>{item.ssid || '—'}</bdi></td>
                  <td data-label="事件"><span data-event={item.event}>{events[item.event]}</span></td>
                  <td data-label="原因">{item.reason || '—'}</td>
                </tr>
              ))}</tbody>
            </table>
          </div>
          <Group gap="xs" mt="md" justify="space-between">
            <span className={styles.meta}>共 {data.total} 条</span>
            {pages && pages > 1 && <Pagination total={pages} value={page} onChange={setPage}
              size="sm" siblings={0} boundaries={1} gap={4} getControlProps={control => ({
                'aria-label': control === 'previous' ? '上一页' : '下一页',
              })} />}
          </Group>
        </>}
      </Modal>
    </>
  );
}
