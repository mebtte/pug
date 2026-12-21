import { Alert, Button, Loader } from '@mantine/core';
import { AlertCircle } from 'lucide-react';
import { message } from '../api/client';
import styles from './shared.module.css';

export function Pending() {
  return <div className={styles.pending} role="status" aria-label="加载中"><Loader size="sm" /></div>;
}

export function Failure({ error, retry }: { error: unknown; retry?: () => void }) {
  return (
    <Alert color="red" icon={<AlertCircle size={18} />}>
      {message(error)}
      {retry && <Button variant="subtle" size="compact-sm" color="red" ml="xs" onClick={retry}>重试</Button>}
    </Alert>
  );
}
