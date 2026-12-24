import { Alert } from '@mantine/core';
import { AlertTriangle } from 'lucide-react';

export function RootWarning({ user }: { user: string }) {
  if (user !== 'root') return null;
  return (
    <Alert color="orange" icon={<AlertTriangle size={17} />}>
      root 拥有系统最高权限. 请确认脚本及其调用的程序可信.
    </Alert>
  );
}
