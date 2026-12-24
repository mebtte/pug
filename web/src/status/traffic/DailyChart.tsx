import { useState, type KeyboardEvent, type PointerEvent } from 'react';
import { ActionIcon } from '@mantine/core';
import { ArrowDown, ArrowUp, ChevronLeft, ChevronRight } from 'lucide-react';
import { size } from '../../shared/format';
import { chartScale, dateTicks, totalLine, type Day } from './chart';
import styles from './traffic.module.css';

function Dates({ days, limit }: { days: Day[]; limit: number }) {
  return (
    <div className={styles.dates} aria-hidden="true">
      {dateTicks(days.length, limit).map(i => (
        <span key={i} style={{ left: `clamp(17px, ${(i + 0.5) / days.length * 100}%, 100% - 17px)` }}>
          {days[i].date.slice(5)}
        </span>
      ))}
    </div>
  );
}

function Bars({ days, index, ceiling }: { days: Day[]; index: number; ceiling: number }) {
  const height = (bytes: number) => `${bytes / ceiling * 100}%`;
  return (
    <>
      {days.map(({ date, usage }, i) => (
        <div key={date} className={styles.column} data-selected={index === i} aria-hidden="true">
          {usage && !usage.incomplete ? <>
            <div className={styles.stack} style={{ height: height(usage.rx + usage.tx) }}>
              <span style={{ flexGrow: usage.tx }} />
              <span style={{ flexGrow: usage.rx }} />
            </div>
            <span className={styles.point} style={{ bottom: height(usage.rx + usage.tx) }} />
          </> : <span className={styles.gap} />}
        </div>
      ))}
      <svg className={styles.line} viewBox={`0 0 ${days.length} 100`} preserveAspectRatio="none" aria-hidden="true">
        <path d={totalLine(days, ceiling)} fill="none" stroke="currentColor" strokeWidth="2"
          strokeLinejoin="round" vectorEffect="non-scaling-stroke" />
      </svg>
    </>
  );
}

export function DailyChart({ days }: { days: Day[] }) {
  // Keep a historical selection across live refreshes. With no selection, follow today.
  const [selected, select] = useState<string>();
  const last = days.length - 1;
  const found = days.findIndex(item => item.date === selected);
  const index = found < 0 ? last : found;
  const { usage, date } = days[index];
  const { ceiling, ticks, peak } = chartScale(days);
  const status = !usage ? '暂无记录' : usage.incomplete ? '数据不完整' : '';
  const values = [
    { name: '下载', Icon: ArrowDown, value: usage?.rx },
    { name: '上传', Icon: ArrowUp, value: usage?.tx },
    { name: '合计', value: usage && usage.rx + usage.tx },
  ].map(item => ({ ...item, text: item.value == null ? '—' : size(item.value) }));
  const description = [date, status, ...values.map(({ name, text }) => name + ' ' + text)].filter(Boolean).join(', ');

  function choose(i: number) {
    select(i >= last ? undefined : days[Math.max(0, i)].date);
  }
  function navigate(event: KeyboardEvent) {
    const keys: Record<string, number> = {
      ArrowLeft: index - 1, ArrowDown: index - 1, ArrowRight: index + 1, ArrowUp: index + 1, Home: 0, End: last,
    };
    if (keys[event.key] === undefined) return;
    event.preventDefault();
    choose(keys[event.key]);
  }
  function pick(event: PointerEvent<HTMLDivElement>) {
    if (!event.isPrimary) return;
    if (event.type === 'pointerdown') event.currentTarget.setPointerCapture(event.pointerId);
    else if (event.pointerType !== 'mouse' && !event.currentTarget.hasPointerCapture(event.pointerId)) return;
    const bounds = event.currentTarget.getBoundingClientRect();
    choose(Math.floor((event.clientX - bounds.left) / bounds.width * days.length));
  }

  return (
    <>
      <div className={styles.chart}>
        <div className={styles.scale} aria-hidden="true">
          {ticks.map((label, i) => <span key={i}>{label}</span>)}
        </div>
        <div className={styles.plot} role="slider" aria-label="每日流量" tabIndex={0}
          aria-valuemin={1} aria-valuemax={days.length} aria-valuenow={index + 1} aria-valuetext={description}
          data-dense={days.length > 7} onPointerDown={pick} onPointerMove={pick} onKeyDown={navigate}>
          <Bars days={days} index={index} ceiling={ceiling} />
          {!peak && days.every(row => row.usage && !row.usage.incomplete) &&
            <span className={styles.zero}>暂无流量</span>}
        </div>
        <Dates days={days} limit={7} />
        <Dates days={days} limit={4} />
      </div>
      <div className={styles.selection}>
        <div className={styles.picker}>
          <ActionIcon size="lg" variant="subtle" aria-label="前一天" disabled={!index}
            onClick={() => choose(index - 1)}><ChevronLeft size={17} /></ActionIcon>
          <time dateTime={date}>{date}</time>
          <ActionIcon size="lg" variant="subtle" aria-label="后一天" disabled={index === last}
            onClick={() => choose(index + 1)}><ChevronRight size={17} /></ActionIcon>
          {status && <span>{status}</span>}
        </div>
        <dl className={styles.legend} aria-live="polite" aria-atomic="true">
          {values.map(({ name, Icon, text }) => (
            <div key={name}>
              <dt>{Icon ? <Icon size={15} /> : <i />}{name}</dt>
              <dd>{text}</dd>
            </div>
          ))}
        </dl>
      </div>
    </>
  );
}
