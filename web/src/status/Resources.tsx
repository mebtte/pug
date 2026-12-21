import { Cpu, MemoryStick } from 'lucide-react';
import type { Snapshot } from '../api/types';
import { size, usage } from '../shared/format';
import type { Point } from './history';
import { Trend } from './Trend';
import styles from './status.module.css';

export function Resources({ snapshot, history }: { snapshot: Snapshot; history: Point[] }) {
  const { cpu, memory, swap } = snapshot;
  return (
    <>
      <section className={styles.card}>
        <div className={styles.heading}>
          <h2><Cpu size={18} />CPU</h2>
          <span>{cpu.cores} 核</span>
        </div>
        <div className={styles.value}>
          <strong>{cpu.usage.toFixed(1)}<small>%</small></strong>
          <Trend history={history} series={[{ key: 'cpu', color: '#d47739' }]} />
        </div>
        <div className={styles.detail}>
          <span>负载 (1 / 5 / 15 分钟)</span>
          <b>{cpu.load.map((value) => value.toFixed(2)).join(' / ')}</b>
        </div>
      </section>
      <section className={styles.card}>
        <div className={styles.heading}>
          <h2><MemoryStick size={18} />内存</h2>
          <span>{size(memory.used)} / {size(memory.total)}</span>
        </div>
        <div className={styles.value}>
          <strong>{usage(memory).toFixed(1)}<small>%</small></strong>
          <Trend history={history} series={[{ key: 'memory', color: '#268971' }]} />
        </div>
        <div className={styles.detail}>
          <span>可用 <b>{size(memory.available)}</b></span>
          <span>Swap <b>{swap.total ? `${size(swap.used)} / ${size(swap.total)}` : '未启用'}</b></span>
        </div>
      </section>
    </>
  );
}
