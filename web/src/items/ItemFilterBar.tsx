import { Banner } from '@astryxdesign/core/Banner';
import { Button } from '@astryxdesign/core/Button';
import { PowerSearch } from '@astryxdesign/core/PowerSearch';
import { useQuery } from '@tanstack/react-query';
import { useMemo } from 'react';
import { itemFieldsQuery } from '../fields/fields-query';
import { tagsQuery } from '../tags/tags-query';
import { filterConfig, tokensOf, withTokens } from './filter-tokens';
import type { ItemFilter } from './item-filter';

interface ItemFilterBarProps {
  filter: ItemFilter;
  onChange: (filter: ItemFilter) => void;
}

/** Shows and changes the tags, custom fields and archived items of the filter. */
export function ItemFilterBar({ filter, onChange }: ItemFilterBarProps) {
  const tags = useQuery(tagsQuery);
  const fields = useQuery(itemFieldsQuery);
  const config = useMemo(
    () => filterConfig(tags.data ?? [], fields.data ?? []),
    [tags.data, fields.data],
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
      label="Filter items"
      placeholder="Filter by tag, field or archived"
      config={config}
      filters={tokensOf(filter, config)}
      onChange={(tokens) => onChange(withTokens(filter, tokens))}
      isDisabled={tags.isPending || fields.isPending}
    />
  );
}
