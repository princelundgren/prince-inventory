import react from '@vitejs/plugin-react';
import { defineConfig } from 'vite';

export default defineConfig({
  plugins: [react()],
  build: { license: { fileName: 'third-party-licenses.md' } },
  server: {
    proxy: {
      '/api': 'http://127.0.0.1:8080',
    },
  },
});
