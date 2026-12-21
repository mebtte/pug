import { useId } from 'react';
import { interval, type Point } from './history';
import styles from './status.module.css';

type Series = { key: keyof Omit<Point, 'time'>; color: string };

export function Trend({ history, series, ceiling = 100 }: {
  history: Point[];
  series: Series[];
  ceiling?: number;
}) {
  const id = useId();
  const now = history.at(-1)!.time;
  // Keep a fixed time scale so the trace grows from the right as samples arrive.
  return (
    <svg viewBox="0 0 300 72" preserveAspectRatio="none" aria-hidden="true" className={styles.trend}>
      <path d="M0 6H300 M0 36H300 M0 66H300" stroke="#e3e0da" strokeDasharray="3 4" />
      {series.map(({ key, color }) => {
        const gradient = `${id}-${key}`;
        const points = history.map((point) => [
          296 - (now - point.time) / interval * 295,
          66 - Math.min(1, Math.max(0, point[key] / ceiling)) * 60,
        ]);
        const path = 'M' + points.map((pair) => pair.join(' ')).join(' L');
        return (
          <g key={key}>
            <defs>
              <linearGradient id={gradient} x2="0" y2="1">
                <stop offset="0" stopColor={color} stopOpacity=".21" />
                <stop offset="1" stopColor={color} stopOpacity=".015" />
              </linearGradient>
            </defs>
            <path d={`${path}V70H${points[0][0]}Z`} fill={`url(#${gradient})`} />
            <path d={path} stroke={color} strokeWidth="2" fill="none" strokeLinejoin="round"
              vectorEffect="non-scaling-stroke" />
            <circle cx="296" cy={points.at(-1)![1]} r="3.1" fill={color} />
          </g>
        );
      })}
    </svg>
  );
}
