import { lazy, Suspense, useState, useTransition } from 'react';
import { Button, NativeSelect } from '@mantine/core';
import { ArrowDown, ArrowUp, ChartNoAxesCombined, Network } from 'lucide-react';
import type { Snapshot } from '../api/types';
import { size } from '../shared/format';
import type { Point } from './history';
import { defaultDays, periods, trafficPeriod } from './periods';
import { Trend } from './Trend';
import styles from './status.module.css';

const TrafficDialog = lazy(() => import('./traffic/TrafficDialog'));

export function Traffic({ snapshot, history }: { snapshot: Snapshot; history: Point[] }) {
  const { network } = snapshot;
  const [days, setDays] = useState(defaultDays);
  // Load the dialog on first use, then let Mantine finish its close animation.
  const [opened, setOpened] = useState<boolean>();
  const [loading, startTransition] = useTransition();
  const period = trafficPeriod(snapshot, days);
  const ceiling = Math.max(1, ...history.map(({ tx, rx }) => Math.max(tx, rx)));
  const usage = [
    { label: '下载', Icon: ArrowDown, rate: network.rxRate, total: period?.rx, color: '#268971' },
    { label: '上传', Icon: ArrowUp, rate: network.txRate, total: period?.tx, color: '#d47739' },
  ];

  return (
    <section className={`${styles.card} ${styles.traffic}`}>
      <div className={styles.heading}>
        <h2><Network size={18} />物理网卡流量</h2>
        <span>最近 60 秒</span>
      </div>
      <div className={styles.rates}>
        {usage.map(({ label, rate, color, Icon }) => (
          <div key={label}>
            <span style={{ color }}><Icon size={15} />{label}</span>
            <b>{size(rate)}/s</b>
          </div>
        ))}
      </div>
      <Trend history={history} ceiling={ceiling}
        series={[{ key: 'rx', color: usage[0].color }, { key: 'tx', color: usage[1].color }]} />
      <div className={styles.detail}>
        <NativeSelect aria-label="流量统计范围" size="xs" data={periods} value={String(days)}
          onChange={event => setDays(Number(event.currentTarget.value))} />
        {usage.map(({ label, total }) => (
          <span key={label}>{label} <b>{total == null ? '—' : size(total)}</b></span>
        ))}
      </div>
      <div className={styles.caption}>
        <div>
          <span>{period ? `${period.start} 起` : '暂时无法读取流量统计'}</span>
          {period?.incomplete && <span>部分时段数据缺失</span>}
        </div>
        <Button variant="subtle" size="compact-sm" leftSection={<ChartNoAxesCombined size={15} />}
          aria-haspopup="dialog" loading={loading} onClick={() => startTransition(() => setOpened(true))}>详细</Button>
      </div>
      <Suspense>
        {opened !== undefined && <TrafficDialog opened={opened} onClose={() => setOpened(false)}
          snapshot={snapshot} days={days} onDays={setDays} />}
      </Suspense>
    </section>
  );
}
