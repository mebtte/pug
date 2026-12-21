import { Progress } from '@mantine/core';
import { HardDrive } from 'lucide-react';
import type { Snapshot } from '../api/types';
import { size, usage } from '../shared/format';
import styles from './status.module.css';

export function Disks({ disks }: Pick<Snapshot, 'disks'>) {
  return (
    <section className={styles.card}>
      <div className={styles.heading}>
        <h2><HardDrive size={18} />磁盘</h2>
        <span>{disks.length} 个挂载点</span>
      </div>
      <div className={styles.disks}>
        {disks.length === 0 && <p>暂无磁盘信息</p>}
        {disks.map((disk, index) => {
          const percent = usage(disk);
          return (
            <div key={index}>
              <div className={styles.mount}><b title={disk.mount}>{disk.mount}</b>
                <span>{size(disk.used)} / {size(disk.total)}</span>
                <strong>{percent.toFixed(1)}%</strong>
              </div>
              <Progress value={percent} size={7} radius="xl" aria-label={disk.mount}
                color={percent >= 90 ? 'red' : '#d48b51'} />
            </div>
          );
        })}
      </div>
    </section>
  );
}
