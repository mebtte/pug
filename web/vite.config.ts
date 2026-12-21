import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';

export function devBase(value = '/') {
  if (value === '/') return '/';
  const base = value.replace(/\/$/, '');
  if (!base.startsWith('/') || base.slice(1).split('/').some(
    (part) => !/^[a-z0-9._~-]+$/i.test(part) || part === '.' || part === '..',
  )) throw new Error('Invalid PUG_BASE_PATH');
  return base + '/';
}

export default defineConfig(({ command }) => {
  // A single release build works for every configured prefix. Only dev has a fixed URL.
  const base = command === 'build' ? './' : devBase(process.env.PUG_BASE_PATH);
  return {
    base,
    plugins: [react(), {
      name: 'pug-dev-base',
      apply: 'serve',
      transformIndexHtml(html) {
        return html.replace('<base href="/" />', `<base href="${base}" />`);
      },
    }],
    build: { license: { fileName: 'licenses.txt' } },
    server: {
      host: '127.0.0.1',
      port: 19527,
      strictPort: true,
      proxy: { [`${base}api`]: 'http://127.0.0.1:19528' },
    },
  };
});
