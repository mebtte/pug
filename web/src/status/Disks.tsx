import { Progress } from '@mantine/core';
import { HardDrive } from 'lucide-react';
import type { Snapshot } from '../api/types';
import { size, usage } from '../shared/format';
import styles from './status.module.css';

export function Disks({ disks }: Pick<Snapshot, 'disks'>) {
  return (
    <section className={styles.card}>
      <div className={styles.heading}>
        <h2><HardDrive size={18} />物理磁盘</h2>
        <span>{disks.length} 块</span>
      </div>
      <div className={styles.disks}>
        {disks.length === 0 && <p>暂无磁盘信息</p>}
        {disks.map(({ name, used, total }) => {
          const percent = used === null ? null : usage({ used, total });
          return (
            <div key={name}>
              <div className={styles.disk}>
                <b title={name}>{name}</b>
                <span title="已挂载文件系统的已用空间 / 整盘容量">
                  {used === null ? '占用未知' : size(used)} / {size(total)}
                </span>
                {percent !== null && <strong>{percent.toFixed(1)}%</strong>}
              </div>
              {percent !== null && (
                <Progress value={percent} size={7} radius="xl" aria-label={`${name} 占用率`}
                  color={percent >= 90 ? 'red' : '#d48b51'} />
              )}
            </div>
          );
        })}
      </div>
    </section>
  );
}
