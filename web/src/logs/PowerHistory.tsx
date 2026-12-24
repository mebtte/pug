import { localTime } from '../shared/format';
import { clockDuration, powerCycles, type HistoryData } from './cycles';
import { useClock } from '../shared/useClock';
import styles from './power.module.css';

function LiveDuration({ seconds, updatedAt }: { seconds: number; updatedAt: number }) {
  // Only the current row ticks. Anchor the counter to the latest server sample.
  return clockDuration(useClock(seconds, updatedAt));
}

function Timestamp({ time, timezone }: { time: number | null; timezone: string }) {
  return time === null ? <span className={styles.muted}>未记录</span> : (
    <time dateTime={new Date(time * 1000).toISOString()}>{localTime(time, timezone)}</time>
  );
}

export function PowerHistory({ data, updatedAt }: { data: HistoryData; updatedAt: number }) {
  const cycles = powerCycles(data);
  if (!cycles.length) return <p role="status" className={styles.empty}>暂无开关机记录</p>;
  return (
    <div className={styles.list}>
      <table aria-label="最近开关机记录">
        <thead><tr><th>开机时间</th><th>关机时间</th><th>运行时长</th></tr></thead>
        <tbody>
          {cycles.map(({ started, stopped, liveSeconds }) => (
            <tr key={`${started}-${stopped}`}>
              <td data-label="开机时间">
                <div className={styles.start}>
                  <Timestamp time={started} timezone={data.timezone} />
                  {liveSeconds !== null && <span className={styles.current}>本次开机</span>}
                </div>
              </td>
              <td data-label="关机时间">
                {liveSeconds !== null ? '-' : <Timestamp time={stopped} timezone={data.timezone} />}
              </td>
              <td data-label="运行时长">
                {liveSeconds !== null ? <LiveDuration seconds={liveSeconds} updatedAt={updatedAt} />
                  : started !== null && stopped !== null ? clockDuration(stopped - started) : '-'}
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}
