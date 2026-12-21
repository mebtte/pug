import { ArrowDown, ArrowUp, Network } from 'lucide-react';
import type { Snapshot } from '../api/types';
import { size } from '../shared/format';
import type { Point } from './history';
import { Trend } from './Trend';
import styles from './status.module.css';

export function Traffic({ snapshot, history }: { snapshot: Snapshot; history: Point[] }) {
  const { network } = snapshot;
  const ceiling = Math.max(1, ...history.map(({ tx, rx }) => Math.max(tx, rx)));
  const usage = [
    { label: '下载', Icon: ArrowDown, rate: network.rxRate, total: network.rx, color: '#268971' },
    { label: '上传', Icon: ArrowUp, rate: network.txRate, total: network.tx, color: '#d47739' },
  ];

  return (
    <section className={styles.card}>
      <div className={styles.heading}>
        <h2><Network size={18} />网络</h2>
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
        {usage.map(({ label, total }) => (
          <span key={label}>累计{label} <b>{size(total)}</b></span>
        ))}
      </div>
    </section>
  );
}
