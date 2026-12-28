import { Banner } from '@astryxdesign/core/Banner';
import { Button } from '@astryxdesign/core/Button';
import { PowerSearch, type PowerSearchFilter } from '@astryxdesign/core/PowerSearch';
import type { SearchSource } from '@astryxdesign/core/Typeahead';
import { VStack } from '@astryxdesign/core/VStack';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { useMemo } from 'react';
import {
  fieldValuesQuery,
  itemFieldsQuery,
  scopedFieldValuesQuery,
} from '../fields/fields-query';
import { tagsQuery } from '../tags/tags-query';
import { FilterButtons } from './FilterButtons';
import {
  createFieldValueSearchSource,
  filterConfig,
  tokensOf,
  withLoadedTokens,
  withTokens,
} from './filter-tokens';
import type { ItemFilter } from './item-filter';

interface ItemFilterBarProps {
  filter: ItemFilter;
  onChange: (filter: ItemFilter) => void;
}

/** Unified smart search and filter bar with value-only autocomplete and faceted filter buttons. */
export function ItemFilterBar({ filter, onChange }: ItemFilterBarProps) {
  const queryClient = useQueryClient();
  const tags = useQuery(tagsQuery);
  const fields = useQuery(itemFieldsQuery);
  const archived = filter.archived && filter.archived !== 'exclude' ? filter.archived : undefined;
  const fieldValueSources = useMemo(() => {
    const sources: Record<string, SearchSource> = {};
    for (const field of fields.data ?? []) {
      if (field.field_type === 'text') {
        sources[field.key] = createFieldValueSearchSource(() =>
          archived
            ? queryClient.fetchQuery({
                ...scopedFieldValuesQuery(field.key, { archived }),
                staleTime: 30_000,
              })
            : queryClient.fetchQuery({
                ...fieldValuesQuery('item', field.key),
                staleTime: 30_000,
              }),
        );
      }
    }
    return sources;
  }, [fields.data, queryClient, archived]);
  const config = useMemo(
    () => filterConfig(tags.data ?? [], fields.data ?? [], fieldValueSources),
    [tags.data, fields.data, fieldValueSources],
  );
  const tokens = useMemo(() => tokensOf(filter, config), [filter, config]);
  const buttonFilter = useMemo(() => withTokens(filter, tokens), [filter, tokens]);
  const failed = [tags, fields].filter(({ isLoadingError }) => isLoadingError);
  const isReady = failed.length === 0 && !tags.isPending && !fields.isPending;
  const changeTokens = (nextTokens: readonly PowerSearchFilter[]) =>
    onChange(
      withLoadedTokens(filter, nextTokens, {
        tags: tags.data !== undefined,
        fields: fields.data !== undefined,
      }),
    );

  return (
    <VStack gap={2}>
      {failed.length > 0 && (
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
      )}
      <PowerSearch
        label="Search and filter items"
        placeholder="Search items, tags, or fields…"
        startIcon="search"
        config={config}
        filters={tokens}
        onChange={changeTokens}
      />
      {isReady && (
        <FilterButtons
          filter={buttonFilter}
          tags={tags.data ?? []}
          fields={fields.data ?? []}
          onChange={onChange}
        />
      )}
    </VStack>
  );
}
