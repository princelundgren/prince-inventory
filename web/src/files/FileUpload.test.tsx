import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { renderToStaticMarkup } from 'react-dom/server';
import { expect, test } from 'vitest';
import { FileUpload } from './FileUpload';

test('offers a button for the file picker, for several files', () => {
  const queryClient = new QueryClient();

  const html = renderToStaticMarkup(
    <QueryClientProvider client={queryClient}>
      <FileUpload entityType="item" id={1} tileSize="4rem" />
    </QueryClientProvider>,
  );

  expect(html).toMatch(/<input[^>]*type="file"[^>]*multiple=""/);
  expect(html).toContain('<button');
  expect(html).toContain('Add files');
});
