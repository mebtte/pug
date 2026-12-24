import { CircleCheck, CircleX, Info } from 'lucide-react';
import { localTime } from '../shared/format';
import { categories, results, type LogPage } from './api';
import styles from './logs.module.css';

const icons = { success: CircleCheck, failure: CircleX, info: Info };

export function Records({ data }: { data: LogPage }) {
  return (
    <div className={styles.scroll}>
      <table aria-label="操作和事件">
        <thead>
          <tr><th>时间</th><th>类别</th><th>事件</th><th>操作者 / 来源 IP</th><th>结果</th></tr>
        </thead>
        <tbody>
          {data.records.map(record => {
            const Icon = icons[record.result];
            return (
              <tr key={record.id}>
                <td className={styles.time}>
                  <time dateTime={new Date(record.time * 1000).toISOString()}>{localTime(record.time, data.timezone)}</time>
                </td>
                <td className={styles.category}>{categories[record.category]}</td>
                <td className={styles.event}>
                  <strong>{record.action}</strong>
                  {record.detail && <p className={styles.muted}><bdi>{record.detail}</bdi></p>}
                </td>
                <td className={styles.actor}>
                  <bdi>{record.actor}</bdi>
                  {record.ip && <span className={styles.muted}>{record.ip}</span>}
                </td>
                <td className={styles.result}>
                  <span className={styles.badge} data-result={record.result}>
                    <Icon size={14} />{results[record.result]}
                  </span>
                </td>
              </tr>
            );
          })}
        </tbody>
      </table>
    </div>
  );
}
