import { Modal, SegmentedControl } from '@mantine/core';
import { useQuery } from '@tanstack/react-query';
import { request } from '../../api/client';
import type { Snapshot } from '../../api/types';
import { Failure, Pending } from '../../shared/Feedback';
import { hostDate, periods } from '../periods';
import { chartDays, type DailyTraffic } from './chart';
import { DailyChart } from './DailyChart';
import styles from './traffic.module.css';

type Props = {
  opened: boolean;
  onClose: () => void;
  snapshot: Snapshot;
  days: number;
  onDays: (value: number) => void;
};

// The modal mounts this query on demand. All five windows share the same daily records.
function Details({ snapshot, days }: Pick<Props, 'snapshot' | 'days'>) {
  const query = useQuery({
    queryKey: ['status', 'traffic', snapshot.timezone, hostDate(snapshot)],
    queryFn: ({ signal }) => request<DailyTraffic>('status/traffic', 'GET', undefined, signal),
    gcTime: 0,
    refetchOnWindowFocus: false,
  });
  if (query.isPending) return <Pending />;
  if (query.error) return <Failure error={query.error} retry={query.refetch} />;
  const rows = chartDays(query.data, snapshot, days);
  return rows.some(row => row.usage)
    ? <DailyChart key={days} days={rows} /> : <p className={styles.empty}>暂无流量记录</p>;
}

export default function TrafficDialog({ opened, onClose, snapshot, days, onDays }: Props) {
  return (
    <Modal opened={opened} onClose={onClose} centered size="46rem" radius="lg" xOffset="3vw"
      title={<strong>物理网卡每日流量</strong>} closeButtonProps={{ 'aria-label': '关闭' }}
      classNames={{ body: styles.body }}>
      <SegmentedControl aria-label="每日流量范围" data={periods} value={String(days)}
        onChange={value => onDays(Number(value))} classNames={{ root: styles.ranges, label: styles.label }} />
      <Details snapshot={snapshot} days={days} />
    </Modal>
  );
}
