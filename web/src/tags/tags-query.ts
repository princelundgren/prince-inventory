import { queryOptions } from '@tanstack/react-query';
import { listTags } from '../api/generated/client';
import type { Tag } from '../api/generated/model';

const LARGEST_PAGE = 200;

/** Every tag, however many pages the server has. */
export const tagsQuery = queryOptions({
  queryKey: ['tags'],
  queryFn: ({ signal }) => allTags(signal),
});

export async function allTags(signal: AbortSignal): Promise<Tag[]> {
  const tags: Tag[] = [];
  for (;;) {
    const page = await listTags({ limit: LARGEST_PAGE, offset: tags.length }, { signal });
    tags.push(...page.items);
    if (page.items.length === 0 || tags.length >= page.total) {
      return tags;
    }
  }
}
