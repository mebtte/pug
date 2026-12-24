import { useEffect, useState } from 'react';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import { useNavigate } from 'react-router';
import { useSidebarNavigation } from '../app/navigation';
import { readTask, requestId, summary, type Command, type execute } from './api';
import { changed, edit, type Draft } from './form';
import { clearTaskHistory } from './historyCache';
import type { Preset, Snapshot, Summary, Task } from './types';

type Destination = 'new' | Preset['action'] | 'list' | 'restore' | { to: string };

export function useWorkspace(snapshot: Snapshot) {
  const client = useQueryClient();
  const navigate = useNavigate();
  const [draft, setDraft] = useState<Draft | null>(null);
  const [command, ask] = useState<Command | null>(null);
  const [leaving, setLeaving] = useState<Destination | null>(null);
  const load = useMutation({ mutationFn: readTask });
  const dirty = draft && changed(draft);
  useSidebarNavigation(draft ? to => go(to === '/tasks' ? 'list' : { to }) : null);

  useEffect(() => {
    if (!dirty) return;
    const protect = (event: BeforeUnloadEvent) => event.preventDefault();
    window.addEventListener('beforeunload', protect);
    return () => window.removeEventListener('beforeunload', protect);
  }, [dirty]);

  // Cancel any pre-mutation poll before publishing the new revision.
  function publish(update: (items: Summary[]) => Summary[]) {
    const key = ['tasks'];
    void client.cancelQueries({ queryKey: key });
    client.setQueryData<Snapshot>(key, current => current && { ...current, tasks: update(current.tasks) });
    void client.invalidateQueries({ queryKey: key });
  }

  function open(task: Task, keep = false) {
    const next = edit(snapshot, task);
    setDraft(keep && draft ? { ...next, fields: draft.fields } : next);
    publish(items => {
      const index = items.findIndex(item => item.id === task.id);
      return index < 0 ? [summary(task), ...items] : items.with(index, summary(task));
    });
  }

  function select(task: Summary, keep = false) {
    if (load.isPending) return;
    load.mutate(task.id, {
      onSuccess(value) {
        open(value, keep);
        // Scroll only when loading a task. Saving keeps the run button in view.
        window.scrollTo(0, 0);
      },
      onError() { void client.invalidateQueries({ queryKey: ['tasks'] }); },
    });
  }

  function refresh(keep: boolean) {
    if (!draft) return;
    const latest = snapshot.tasks.find(task => task.id === draft.base?.id);
    if (latest) select(latest, keep);
    else setDraft({ ...edit(snapshot, draft.fields.action), fields: draft.fields });
  }

  function go(where: Destination, confirmed = false) {
    if (dirty && !confirmed) return setLeaving(where);
    setLeaving(null);
    if (typeof where === 'object') {
      void navigate(where.to);
      return;
    }
    load.reset();
    if (where === 'restore' && draft) setDraft({ ...draft, fields: draft.initial });
    else if (where === 'reboot' || where === 'backup') setDraft(edit(snapshot, where));
    else setDraft(where === 'new' ? edit(snapshot) : null);
    window.scrollTo(0, 0);
  }

  function done(result: Awaited<ReturnType<typeof execute>>) {
    ask(null);
    if (result.kind === 'save') open(result.task);
    else if (result.kind === 'delete') {
      clearTaskHistory(client, result.id);
      publish(items => items.filter(item => item.id !== result.id));
    } else {
      const { run } = result;
      publish(items => items.map(item => item.id === run.taskId ? { ...item, last: run } : item));
      void client.invalidateQueries({ queryKey: ['task-runs'] });
    }
  }

  return {
    command, ask, done, draft, setDraft, go, leaving, setLeaving, load, select, refresh,
    save: () => draft && ask({ kind: 'save', draft, requestId: requestId() }),
    run: (task: Summary) => ask({ kind: 'run', task, requestId: requestId() }),
    remove: (task: Summary) => ask({ kind: 'delete', task }),
  };
}
