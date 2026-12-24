import { Alert, Button, Group, Text, TextInput } from '@mantine/core';
import { AlertTriangle, Archive, Check, Power, SquareTerminal } from 'lucide-react';
import { RebootWarning } from '../reboot/RebootNow';
import shared from '../shared/shared.module.css';
import { Backup } from './backup/Backup';
import { changed, problem, stale, type Draft, type Fields } from './form';
import { PlanEditor } from './PlanEditor';
import { RunButton } from './RunButton';
import { Script } from './Script';
import { presetNames, type Snapshot, type Summary } from './types';
import { usePreview } from './usePreview';
import styles from './editor.module.css';

function Conflict({ latest, draft, timezone, refresh }: {
  latest?: Summary;
  draft: Draft;
  timezone: string;
  refresh: (keep: boolean) => void;
}) {
  const removed = draft.base && !latest;
  const zoneChanged = draft.timezone !== timezone;
  return (
    <Alert color="orange" icon={<AlertTriangle size={17} />}
      title={removed ? '任务已删除' : zoneChanged ? '主机时区已更新' : '任务已更新'}>
      <Text size="sm">
        {removed && '当前草稿可另存为新任务.'}
        {!removed && zoneChanged && `请按新时区 ${timezone} 核对计划. `}
        {latest && '保留草稿后保存, 将以草稿内容替换最新设置.'}
      </Text>
      <Group mt="sm" gap="xs">
        {latest && <Button size="xs" variant="default" onClick={() => refresh(false)}>加载最新值</Button>}
        <Button size="xs" variant="light" onClick={() => refresh(true)}>
          {removed ? '另存为新任务' : '保留草稿'}
        </Button>
      </Group>
    </Alert>
  );
}

export function Editor({ draft, snapshot, setDraft, refresh, cancel, save, run, loading }: {
  draft: Draft;
  snapshot: Snapshot;
  setDraft: (draft: Draft) => void;
  refresh: (keep: boolean) => void;
  cancel: () => void;
  save: () => void;
  run: (task: Summary) => void;
  loading: boolean;
}) {
  const { fields, base } = draft;
  const Icon = fields.action === 'backup' ? Archive : fields.action === 'reboot' ? Power : SquareTerminal;
  const latest = snapshot.tasks.find(t => t.id === base?.id);
  const preview = usePreview(draft, latest, snapshot.timezone);
  const dirty = changed(draft);
  const conflict = stale(draft, latest, snapshot.timezone);
  const invalid = problem(fields, snapshot.users);
  const canSave = (!base || dirty) && !invalid && !conflict && !preview.error && !preview.problem &&
    !preview.loading && preview.timezone === snapshot.timezone;
  const update = (values: Fields) => setDraft({ ...draft, fields: values });
  return (
    <>
      {conflict && <Conflict draft={draft} latest={latest} timezone={snapshot.timezone} refresh={refresh} />}
      <fieldset disabled={loading} className={styles.editor}>
        <section className={`${shared.panel} ${styles.script}`}>
          <div className={styles.body}>
            <Group justify="space-between" gap="xs">
              <h2><Icon size={18} />{fields.action ? presetNames[fields.action] : '任务脚本'}</h2>
              <span role="status" className={styles.status} data-saved={!!base && !dirty}>
                {dirty ? '待保存' : base ? <><Check size={15} />已保存</> : '新建任务'}
              </span>
            </Group>
            <TextInput autoComplete="off" label="任务名称"
              placeholder={fields.action === 'backup' ? '例如 每日备份' : fields.action ? '例如 周末重启' : '例如 网站配置备份'}
              value={fields.name} onChange={event => update({ ...fields, name: event.currentTarget.value })} />
            {fields.action === 'backup' ? (
              <Backup directory={fields.directory} filename={fields.filename}
                change={values => update({ ...fields, ...values })} />
            )
              : fields.action === 'reboot' ? <RebootWarning />
              : <Script fields={fields} users={snapshot.users} patch={values => update({ ...fields, ...values })} />}
            {invalid && (base || dirty) && (
              <Text size="sm" role="alert" c="red">{invalid}</Text>
            )}
          </div>
          <div className={styles.actions}>
            {latest && <RunButton task={latest} run={run} disabled={dirty || conflict || !!invalid || loading} />}
            <Group gap={6} ml="auto">
              {(!base || dirty) && <Button variant="subtle" onClick={cancel}>{base ? '还原' : '取消'}</Button>}
              <Button disabled={!canSave} onClick={save}>保存任务</Button>
            </Group>
          </div>
        </section>
        <section className={`${shared.panel} ${styles.plans}`}>
          <PlanEditor rules={fields.plans} edit={plans => update({ ...fields, plans })} preview={preview} />
        </section>
      </fieldset>
    </>
  );
}
