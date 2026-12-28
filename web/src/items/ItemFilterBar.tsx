import { Banner } from '@astryxdesign/core/Banner';
import { Button } from '@astryxdesign/core/Button';
import { PowerSearch } from '@astryxdesign/core/PowerSearch';
import type { SearchSource } from '@astryxdesign/core/Typeahead';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { useMemo } from 'react';
import { fieldValuesQuery, itemFieldsQuery } from '../fields/fields-query';
import { tagsQuery } from '../tags/tags-query';
import {
  createFieldValueSearchSource,
  filterConfig,
  tokensOf,
  withTokens,
} from './filter-tokens';
import type { ItemFilter } from './item-filter';

interface ItemFilterBarProps {
  filter: ItemFilter;
  onChange: (filter: ItemFilter) => void;
}

/** Unified smart search and filter bar with value-only autocomplete. */
export function ItemFilterBar({ filter, onChange }: ItemFilterBarProps) {
  const queryClient = useQueryClient();
  const tags = useQuery(tagsQuery);
  const fields = useQuery(itemFieldsQuery);
  const fieldValueSources = useMemo(() => {
    const sources: Record<string, SearchSource> = {};
    for (const field of fields.data ?? []) {
      if (field.field_type === 'text') {
        sources[field.key] = createFieldValueSearchSource(() =>
          queryClient.fetchQuery({
            ...fieldValuesQuery('item', field.key),
            staleTime: 30_000,
          }),
        );
      }
    }
    return sources;
  }, [fields.data, queryClient]);
  const config = useMemo(
    () => filterConfig(tags.data ?? [], fields.data ?? [], fieldValueSources),
    [tags.data, fields.data, fieldValueSources],
  );
  const failed = [tags, fields].filter(({ isLoadingError }) => isLoadingError);

  if (failed.length > 0) {
    return (
      <Banner
        status="error"
        title="Could not get the filters"
        description={failed[0]?.error?.message}
        endContent={
          <Button
            label="Try again"
            size="sm"
            onClick={() => failed.forEach((query) => void query.refetch())}
          />
        }
      />
    );
  }
  return (
    <PowerSearch
      label="Search and filter items"
      placeholder="Search items, tags, or fields…"
      startIcon="search"
      config={config}
      filters={tokensOf(filter, config)}
      onChange={(tokens) => onChange(withTokens(filter, tokens))}
      isDisabled={tags.isPending || fields.isPending}
    />
  );
}
