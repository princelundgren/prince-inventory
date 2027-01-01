import { Banner } from '@astryxdesign/core/Banner';
import { Button } from '@astryxdesign/core/Button';
import { HStack } from '@astryxdesign/core/HStack';
import { useMediaQuery } from '@astryxdesign/core/hooks';
import { Kbd } from '@astryxdesign/core/Kbd';
import {
  PowerSearch,
  type PowerSearchFilter,
  type PowerSearchHandle,
} from '@astryxdesign/core/PowerSearch';
import { Skeleton } from '@astryxdesign/core/Skeleton';
import { StackItem } from '@astryxdesign/core/Stack';
import type { SearchSource } from '@astryxdesign/core/Typeahead';
import { VStack } from '@astryxdesign/core/VStack';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { useEffect, useMemo, useRef, type ReactNode } from 'react';
import { useLocation, useNavigationType } from 'react-router';
import {
  fieldValuesQuery,
  itemFieldsQuery,
  scopedFieldValuesQuery,
} from '../fields/fields-query';
import { tagsQuery } from '../tags/tags-query';
import { pinnedFilters } from './filter-buttons';
import { useFilterButtons } from './filter-buttons-query';
import { FilterButtons } from './FilterButtons';
import { FilterSheet } from './FilterSheet';
import {
  createFieldValueSearchSource,
  filterConfig,
  tokensOf,
  withLoadedTokens,
  withTokens,
} from './filter-tokens';
import type { ItemFilter } from './item-filter';
import { NARROW } from './narrow-window';
import { withKnownBounds } from './number-range';
import { wantsSearchFocus } from './search-shortcut';

interface ItemFilterBarProps {
  filter: ItemFilter;
  /** How many items the list has, `undefined` while unknown. */
  total: number | undefined;
  onChange: (filter: ItemFilter) => void;
  /** At the end of the row of filter buttons, which a narrow window does not have. */
  rowEnd: ReactNode;
}

/**
 * Unified smart search and filter bar with value-only autocomplete and the pinned filters' buttons.
 * A narrow window has all filters behind one button beside the search instead.
 * Takes the focus when a navigation asks for the search, as the search shortcut's does.
 */
export function ItemFilterBar({ filter, total, onChange, rowEnd }: ItemFilterBarProps) {
  const queryClient = useQueryClient();
  const search = useRef<PowerSearchHandle>(null);
  const location = useLocation();
  const navigationType = useNavigationType();
  // Browsers do not tell whether there is a keyboard; a mouse or trackpad suggests one.
  const hasFinePointer = useMediaQuery('(hover: hover) and (pointer: fine)');
  const isNarrow = useMediaQuery(NARROW);
  useEffect(() => {
    if (wantsSearchFocus(location.state, navigationType)) {
      search.current?.focusTypeahead();
    }
  }, [location, navigationType]);
  const tags = useQuery(tagsQuery);
  const fields = useQuery(itemFieldsQuery);
  const { stored, choice, toggle } = useFilterButtons(!isNarrow);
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
  const buttonFilter = useMemo(
    () => withKnownBounds(withTokens(filter, tokens), fields.data ?? []),
    [filter, tokens, fields.data],
  );
  const failed = [tags, fields, ...(isNarrow ? [] : [stored])].filter(({ isLoadingError }) => isLoadingError);
  const isReady = failed.length === 0 && !tags.isPending && !fields.isPending;
  const changeTokens = (nextTokens: readonly PowerSearchFilter[]) => {
    const next = withLoadedTokens(filter, nextTokens, {
      tags: tags.data !== undefined,
      fields: fields.data !== undefined,
    });
    onChange(fields.data === undefined ? next : withKnownBounds(next, fields.data));
  };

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
      <HStack gap={2} vAlign="start">
        <StackItem size="fill" style={{ minWidth: 0 }}>
          <PowerSearch
            handleRef={search}
            endContent={hasFinePointer ? <Kbd keys="mod+k" /> : undefined}
            label="Search and filter items"
            placeholder="Search items, tags, or fields…"
            startIcon="search"
            config={config}
            filters={tokens}
            onChange={changeTokens}
          />
        </StackItem>
        {isNarrow && (
          <FilterSheet
            filter={buttonFilter}
            tags={tags.data ?? []}
            fields={fields.data ?? []}
            total={total}
            isDisabled={!isReady}
            onChange={onChange}
          />
        )}
      </HStack>
      {!isNarrow && (
        <HStack gap={2} wrap="wrap" vAlign="center">
          {isReady && choice !== undefined ? (
            <FilterButtons
              filter={buttonFilter}
              tags={tags.data ?? []}
              fields={fields.data ?? []}
              pinned={pinnedFilters(choice, fields.data ?? [])}
              onTogglePin={(id) => toggle(fields.data ?? [], id)}
              onChange={onChange}
            />
          ) : (
            failed.length === 0 && (
              // The default buttons and All filters.
              <HStack gap={2} wrap="wrap" aria-hidden="true">
                {[0, 1, 2, 3].map((index) => (
                  <Skeleton
                    key={index}
                    width="calc(var(--spacing-12) * 2)"
                    height="var(--size-element-sm)"
                    index={index}
                  />
                ))}
              </HStack>
            )
          )}
          <HStack gap={3} vAlign="center" style={{ marginInlineStart: 'auto' }}>
            {rowEnd}
          </HStack>
        </HStack>
      )}
    </VStack>
  );
}
