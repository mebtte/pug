import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import { BrowserRouter } from 'react-router';
import { MantineProvider, createTheme } from '@mantine/core';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import '@mantine/core/styles.layer.css';
import './app/base.css';
import { App } from './app/App';
import { basePath } from './shared/path';

const theme = createTheme({
  fontFamily: 'Manrope, "PingFang SC", "Microsoft YaHei", system-ui, sans-serif',
  primaryColor: 'caramel',
  colors: {
    caramel: [
      '#fff6ed', '#ffead6', '#ffd4ad', '#ffb678', '#fc9550',
      '#ef7c33', '#bd581e', '#a74b17', '#903d19', '#743419',
    ],
  },
  defaultRadius: 'md',
  cursorType: 'pointer',
});

const client = new QueryClient({
  defaultOptions: {
    queries: { retry: false },
    // A disconnected browser must not queue and later replay login or system changes.
    mutations: { retry: false, networkMode: 'always', gcTime: 0 },
  },
});

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <MantineProvider theme={theme}>
      <QueryClientProvider client={client}>
        <BrowserRouter basename={basePath()}>
          <App />
        </BrowserRouter>
      </QueryClientProvider>
    </MantineProvider>
  </StrictMode>,
);
