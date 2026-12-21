// The Rust server (or Vite during development) sets <base> before the app loads.
// Read only the pathname so API and asset URLs always stay on this origin.
export function basePath() {
  return typeof document === 'undefined' ? '/' : new URL(document.baseURI).pathname;
}

export function localPath(relative: string) {
  return basePath() + relative;
}
