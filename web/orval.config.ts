import { defineConfig } from 'orval';

export default defineConfig({
  inventory: {
    input: {
      target: './openapi.json',
      // `request` reads answers as JSON; the browser downloads a file itself, through a link.
      filters: { mode: 'exclude', operationIds: ['download_attachment'] },
    },
    output: {
      client: 'fetch',
      target: './src/api/generated/client.ts',
      schemas: './src/api/generated/model',
      clean: true,
      urlEncodeParameters: true,
      override: {
        mutator: { path: './src/api/request.ts', name: 'request' },
        fetch: { includeHttpResponseReturnType: false },
      },
    },
  },
});
