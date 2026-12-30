import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { renderToStaticMarkup } from 'react-dom/server';
import { expect, test } from 'vitest';
import { DRAWING_URLS } from '../pictures/drawings';
import { picturesQuery } from '../pictures/pictures';
import { ItemThumbnail } from './ItemThumbnail';

function render(attachmentId: number | null, picture: string | null, name = 'Thing'): string {
  const queryClient = new QueryClient();
  queryClient.setQueryData(picturesQuery.queryKey, [
    { id: 'mallet', name: 'Mallet', category: 'Hand tools', words: [], drawing: 'hammer' },
  ]);
  return renderToStaticMarkup(
    <QueryClientProvider client={queryClient}>
      <ItemThumbnail attachmentId={attachmentId} picture={picture} name={name} />
    </QueryClientProvider>,
  );
}

test('shows the photo, else the chosen drawing, else a suggested one, else a placeholder', () => {
  const drawing = `src="${DRAWING_URLS.get('hammer')}"`;

  expect(render(4, 'mallet')).toContain('/attachments/4/thumbnail');
  expect(render(4, 'mallet')).not.toContain(drawing);
  expect(render(4, null, 'Rubber mallet')).not.toContain(drawing);
  expect(render(null, null, 'Rubber mallet')).toContain(drawing);
  expect(render(null, 'not-in-this-library', 'Rubber mallet')).not.toContain('<img');
  expect(render(null, 'mallet')).toContain(drawing);
  expect(render(null, 'not-in-this-library')).not.toContain('<img');
  expect(render(null, null)).not.toContain('<img');
});
