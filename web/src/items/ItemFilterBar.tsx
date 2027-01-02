import { Banner } from '@astryxdesign/core/Banner';
import { Button } from '@astryxdesign/core/Button';
import { HStack } from '@astryxdesign/core/HStack';
import { useMediaQuery } from '@astryxdesign/core/hooks';
import { Skeleton } from '@astryxdesign/core/Skeleton';
import { StackItem } from '@astryxdesign/core/Stack';
import { VStack } from '@astryxdesign/core/VStack';
import { useQuery } from '@tanstack/react-query';
import { useEffect, useRef, type ReactNode } from 'react';
import { useLocation, useNavigationType } from 'react-router';
import { itemFieldsQuery } from '../fields/fields-query';
import { tagsQuery } from '../tags/tags-query';
import { pinnedFilters } from './filter-buttons';
import { useFilterButtons } from './filter-buttons-query';
import { FilterButtons } from './FilterButtons';
import { FilterSheet } from './FilterSheet';
import { withoutUnknown, type ItemFilter } from './item-filter';
import { NARROW } from './narrow-window';
import { withKnownBounds } from './number-range';
import { SearchBox } from './SearchBox';
import { withQuery } from './search-text';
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
 * The search box and the pinned filters' buttons.
 * A narrow window has all filters behind one button beside the search instead.
 * Takes the focus when a navigation asks for the search, as the search shortcut's does.
 */
export function ItemFilterBar({ filter, total, onChange, rowEnd }: ItemFilterBarProps) {
  const search = useRef<HTMLInputElement>(null);
  const location = useLocation();
  const navigationType = useNavigationType();
  const isNarrow = useMediaQuery(NARROW);
  useEffect(() => {
    if (wantsSearchFocus(location.state, navigationType)) {
      search.current?.focus();
    }
  }, [location, navigationType]);
  const tags = useQuery(tagsQuery);
  const fields = useQuery(itemFieldsQuery);
  const { stored, choice, toggle } = useFilterButtons(!isNarrow);
  const failed = [tags, fields, ...(isNarrow ? [] : [stored])].filter(({ isLoadingError }) => isLoadingError);
  const isReady = failed.length === 0 && !tags.isPending && !fields.isPending;
  const known = (changed: ItemFilter) => {
    const next = withoutUnknown(changed, tags.data, fields.data);
    return fields.data === undefined ? next : withKnownBounds(next, fields.data);
  };
  const change = (changed: ItemFilter) => onChange(known(changed));
  // The buttons change the filter from its first page.
  const buttonFilter = { ...known(filter), offset: undefined };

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
          <SearchBox
            ref={search}
            value={filter.q ?? ''}
            onSearch={(text) => change(withQuery(filter, text))}
          />
        </StackItem>
        {isNarrow && (
          <FilterSheet
            filter={buttonFilter}
            tags={tags.data ?? []}
            fields={fields.data ?? []}
            total={total}
            isDisabled={!isReady}
            onChange={change}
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
              onChange={change}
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
