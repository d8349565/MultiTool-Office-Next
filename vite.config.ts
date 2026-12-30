import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';

export default defineConfig({
  plugins: [react()],
  server: { port: 1420, strictPort: true, watch: { ignored: ['**/.tools/**'] } },
  clearScreen: false,
  build: {
    target: 'es2022',
    rollupOptions: {
      output: {
        manualChunks(id) {
          if (id.includes('node_modules')) {
            if (id.includes('@fluentui')) return 'vendor-fluent';
            if (id.includes('@phosphor-icons')) return 'vendor-icons';
            if (id.includes('react-markdown') || id.includes('remark') || id.includes('unified') || id.includes('micromark') || id.includes('mdast') || id.includes('hast')) return 'vendor-markdown';
            if (id.includes('@earendil-works')) return 'vendor-agent';
            if (id.includes('react') || id.includes('scheduler')) return 'vendor-react';
          }
          return undefined;
        },
      },
    },
  },
});
