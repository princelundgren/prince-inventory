import react from '@vitejs/plugin-react';
import { defineConfig } from 'vite';

export default defineConfig({
  plugins: [react()],
  build: { license: { fileName: 'third-party-licenses.md' } },
  server: {
    proxy: {
      // The server takes passkeys only if `Host` is the page's, which the string form rewrites.
      '/api': { target: 'http://127.0.0.1:8080', changeOrigin: false },
    },
  },
});
