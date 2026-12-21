import { useState } from 'react';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import { Button, Group, Text } from '@mantine/core';
import { Check, Globe2, Plus } from 'lucide-react';
import { publish } from '../api/revision';
import { Failure } from '../shared/Feedback';
import { PlanRow } from './PlanRow';
import { Conflict, Confirm } from './Review';
import { edit, maxPlans, newPlan, stale, submission, update, validate, type Draft, type Plan, type Schedule } from './plans';
import styles from './reboot.module.css';

export function Editor({ latest }: { latest: Schedule }) {
  const client = useQueryClient();
  const [draft, setDraft] = useState<Draft | null>(null);
  const [reviewing, review] = useState(false);
  const save = useMutation({ mutationFn: update });
  const base = draft?.base ?? latest;
  const plans = draft?.plans ?? latest.plans;
  const conflict = stale(draft, latest);
  const change = submission(draft, latest);
  const problem = validate(plans);

  function revise(next: Plan[] | null) {
    save.reset();
    setDraft(next && edit(base, next));
    review(false);
  }

  function confirm() {
    if (!change || save.isPending) return;
    review(false);
    save.mutate(change, {
      onSuccess({ current, saved }) {
        publish(client, 'reboot', current);
        if (saved) setDraft(null);
      },
    });
  }

  return (
    <>
      <Group justify="space-between" gap="sm">
        <h2 className={styles.heading}><Globe2 size={18} />系统时区 <span>{base.timezone}</span></h2>
        <Button leftSection={<Plus size={16} />} size="xs" variant="light"
          disabled={save.isPending || plans.length >= maxPlans} onClick={() => revise([...plans, newPlan()])}>
          添加计划
        </Button>
      </Group>
      <Text size="sm" c="var(--muted)" mt={10}>按系统时区执行, 到点直接重启整台主机. 错过的计划将跳过.</Text>
      <div className={styles.plans}>
        {plans.length === 0 && <p className={styles.empty}>暂无重启计划</p>}
        {plans.map((plan, i) => (
          <PlanRow key={i} plan={plan} number={i + 1} disabled={save.isPending}
            onEdit={(next) => revise(plans.with(i, next))}
            remove={() => revise(plans.toSpliced(i, 1))} />
        ))}
      </div>
      {plans.length === maxPlans && <Text size="sm" c="var(--muted)">已达到 {maxPlans} 条计划的上限</Text>}
      {problem && <Text size="sm" c="red" role="alert">{problem}</Text>}
      {save.error && <Failure error={save.error} />}
      {conflict && !save.isPending && <Conflict latest={latest} discard={() => revise(null)} />}
      <Group gap="sm" mt="md">
        <Button disabled={!change} loading={save.isPending} onClick={() => review(true)}>保存计划</Button>
        {draft && !conflict && <Button disabled={save.isPending} variant="default"
          onClick={() => revise(null)}>放弃修改</Button>}
        {save.data?.saved && save.data.current.revision === latest.revision && (
          <Group gap={5} role="status" c="var(--green)"><Check size={16} />已保存</Group>
        )}
      </Group>
      {reviewing && change && <Confirm plans={plans} timezone={base.timezone}
        dismiss={() => review(false)} submit={confirm} />}
    </>
  );
}
