import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';

export default defineConfig({
  plugins: [react()],
  clearScreen: false,
  envPrefix: ['VITE_', 'TAURI_ENV_*'],
  server: {
    host: '127.0.0.1',
    port: 1420,
    strictPort: true,
    // The Rust build output is several gigabytes of files that change during
    // builds; watching them only produces "resource busy" errors.
    watch: {
      ignored: ['**/src-tauri/**'],
    },
  },
  optimizeDeps: {
    include: [
      'react',
      'react-dom',
      'react-dom/client',
      'react/jsx-runtime',
      'react/jsx-dev-runtime',
      'lucide-react',
      '@tauri-apps/api/core',
      '@tauri-apps/api/event',
      '@tauri-apps/api/window',
    ],
  },
  build: {
    target: 'es2022',
    sourcemap: Boolean(process.env.TAURI_ENV_DEBUG),
  },
});
