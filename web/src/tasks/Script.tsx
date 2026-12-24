import { Group, NativeSelect, TextInput } from '@mantine/core';
import { Code } from './Code';
import { RootWarning } from './RootWarning';
import { interpreters } from './types';
import type { ScriptFields } from './form';
import styles from './editor.module.css';

const shells = Object.entries(interpreters).map(([value, label]) => ({ value, label }));

export function Script({ fields, users, patch }: {
  fields: ScriptFields;
  users: string[];
  patch: (values: Partial<ScriptFields>) => void;
}) {
  const unavailable = !users.includes(fields.user);
  return (
    <>
      <div>
        <Group justify="space-between" gap="xs" mb={8}>
          <label htmlFor="task-code" className={styles.label}>脚本内容</label>
          <NativeSelect className={styles.shell} aria-label="脚本解释器" size="xs" data={shells}
            value={fields.interpreter}
            onChange={event => patch({ interpreter: event.currentTarget.value as ScriptFields['interpreter'] })} />
        </Group>
        <Code interpreter={fields.interpreter} value={fields.code} change={code => patch({ code })} />
      </div>
      <div className={styles.options}>
        <NativeSelect label="执行用户" value={fields.user}
          onChange={event => patch({ user: event.currentTarget.value })}>
          {unavailable && <option disabled value={fields.user}>{fields.user || '请选择'}</option>}
          {users.map(user => <option key={user} value={user}>{user}</option>)}
        </NativeSelect>
        <TextInput label="超时 (分钟)" value={fields.timeout} type="number" min={1} max={1440} step={1}
          onChange={event => patch({ timeout: event.currentTarget.value })} />
      </div>
      {!unavailable && <RootWarning user={fields.user} />}
    </>
  );
}
