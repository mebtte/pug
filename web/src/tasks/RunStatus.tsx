import { CircleCheck, CircleX, Clock3, MinusCircle } from 'lucide-react';
import { statuses, type Run } from './types';
import styles from './table.module.css';

export function RunStatus({ run }: { run: Run | null }) {
  if (!run) return <span className={styles.muted}>待运行</span>;
  const { status } = run;
  const Icon = status === 'success' ? CircleCheck : status === 'running' ? Clock3 :
    status === 'skipped' ? MinusCircle : CircleX;
  return <span className={styles.badge} data-status={status}><Icon size={14} />{statuses[status]}</span>;
}
