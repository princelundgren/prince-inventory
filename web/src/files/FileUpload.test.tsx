import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { renderToStaticMarkup } from 'react-dom/server';
import { expect, test } from 'vitest';
import { FileUpload } from './FileUpload';

test('renders FileInput in dropzone mode with multiple selection and paste guidance', () => {
  const queryClient = new QueryClient();

  const html = renderToStaticMarkup(
    <QueryClientProvider client={queryClient}>
      <FileUpload entityType="item" id={1} />
    </QueryClientProvider>,
  );

  expect(html).toContain('data-mode="dropzone"');
  expect(html).toContain('type="file"');
  expect(html).toContain('multiple=""');
  expect(html).toContain('Add files');
  expect(html).toContain('Drop files here or paste from the clipboard.');
});
