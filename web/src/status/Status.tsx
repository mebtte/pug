import { Clock3, Monitor } from 'lucide-react';
import type { Snapshot } from '../api/types';
import { localTime, uptime } from '../shared/format';
import { Pending } from '../shared/Feedback';
import { useStatus } from './useStatus';
import { Resources } from './Resources';
import { Traffic } from './Traffic';
import { Disks } from './Disks';
import shared from '../shared/shared.module.css';
import styles from './status.module.css';

function Host({ snapshot }: { snapshot: Snapshot }) {
  const rows = [
    ['设备名', snapshot.hostname],
    ['操作系统', snapshot.os],
    ['处理器', snapshot.cpu.model],
    ['系统架构', snapshot.arch],
    ['内核版本', snapshot.kernel],
    ['系统时间', localTime(snapshot.time, snapshot.timezone) + ' · ' + snapshot.timezone],
  ];
  return (
    <section className={`${styles.card} ${styles.host}`}>
      <h2><Monitor size={18} />系统信息</h2>
      <dl>
        {rows.map(([label, value]) => (
          <div key={label}><dt>{label}</dt><dd>{value || '—'}</dd></div>
        ))}
      </dl>
    </section>
  );
}

export function Status() {
  const { snapshot, history, offline } = useStatus();
  return (
    <>
      <div className={shared.pageHeader}>
        <h1>状态</h1>
        <div className={styles.indicator}>
          {snapshot && <span><Clock3 size={15} />已运行 {uptime(snapshot.uptime)}</span>}
          <span role="status" data-live={!!snapshot && !offline}>
            {offline ? '重新连接中' : snapshot ? '实时更新' : '连接中'}
          </span>
        </div>
      </div>
      {snapshot ? (
        <div className={styles.grid}>
          <Resources snapshot={snapshot} history={history} />
          <Traffic snapshot={snapshot} history={history} />
          <Disks disks={snapshot.disks} />
          <Host snapshot={snapshot} />
        </div>
      ) : <Pending />}
    </>
  );
}
