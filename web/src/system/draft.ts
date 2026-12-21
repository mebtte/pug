import type { Preferences, SystemChange } from '../api/types.ts';

export const fields = ['hostname', 'timezone'] as const;
export type Field = typeof fields[number];
export type Draft = { base: SystemChange; values: Preferences };

function settings({ hostname, timezone }: Preferences): Preferences {
  return { hostname, timezone };
}

// Capture the revision the user actually saw. Refetches must never promote an old edit.
export function edit(draft: Draft | null, latest: SystemChange, patch: Partial<Preferences>): Draft | null {
  const base = draft?.base ?? { ...settings(latest), revision: latest.revision };
  const values = { ...(draft?.values ?? settings(base)), ...patch };
  return fields.some((field) => values[field] !== base[field]) ? { base, values } : null;
}

export function isStale(draft: Draft | null, latest: SystemChange) {
  return !!draft && draft.base.revision !== latest.revision;
}

export function submission(draft: Draft | null, latest: SystemChange): SystemChange | null {
  if (!draft || isStale(draft, latest)) return null;
  return { ...draft.values, revision: draft.base.revision };
}

export function overlaps(draft: Draft, latest: SystemChange, field: Field) {
  const { base, values } = draft;
  return base[field] !== latest[field] && values[field] !== base[field] && values[field] !== latest[field];
}

// Only replay fields that still differ from the original values, including after manual undo.
export function rebase(draft: Draft, latest: SystemChange): Draft | null {
  const patch: Partial<Preferences> = {};
  for (const field of fields) {
    if (draft.base[field] !== draft.values[field]) patch[field] = draft.values[field];
  }
  return edit(null, latest, patch);
}
