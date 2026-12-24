import { useEffect, useMemo } from 'react';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { useDebouncedValue } from '@mantine/hooks';
import { request } from '../api/client';
import type { Draft } from './form';
import { encode, ruleProblem } from './plans';
import type { Preview, Summary } from './types';

export function usePreview(draft: Draft, latest: Summary | undefined, timezone: string) {
  const client = useQueryClient();
  const rules = draft.fields.plans;
  const problem = ruleProblem(rules);
  const plans = useMemo(() => rules.map(encode), [rules]);
  const [settled] = useDebouncedValue(plans, 250);
  const saved = rules === draft.initial.plans && draft.base?.revision === latest?.revision;
  const needsPreview = !saved && !problem && plans.length > 0;

  // A preview never sends script text. Key the response by all rules and the
  // host zone so an old request cannot validate a newer edit.
  const preview = useQuery({
    queryKey: ['task-preview', timezone, settled],
    queryFn: ({ signal }) => request<Preview>('tasks/preview', 'POST', { plans: settled }, signal),
    enabled: needsPreview && plans === settled,
    gcTime: 0,
    refetchInterval: ({ state }) => {
      const data = state.data;
      // A monthly or yearly rule can exceed the browser's 32-bit timer limit.
      return data?.next.length ? Math.min(86_400_000, Math.max(1000, (data.next[0] - data.time) * 1000)) : false;
    },
  });
  const zone = needsPreview ? preview.data?.timezone ?? timezone : timezone;
  useEffect(() => {
    if (zone !== timezone) void client.invalidateQueries({ queryKey: ['tasks'] });
  }, [client, zone, timezone]);

  return {
    problem, timezone: zone, retry: preview.refetch, enabled: rules.some(rule => rule.enabled),
    loading: needsPreview && (plans !== settled || preview.isPending),
    error: needsPreview ? preview.error : null,
    next: saved ? latest?.next ?? [] : needsPreview ? preview.data?.next ?? [] : [],
  };
}
