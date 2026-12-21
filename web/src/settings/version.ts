export type VersionInfo = { version: string; updatesEnabled?: boolean };

// Vite can connect to an installed release while the frontend is under development.
export function canCheckUpdates(info: VersionInfo | undefined, development: boolean) {
  return !development && info?.updatesEnabled === true;
}
