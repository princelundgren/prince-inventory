import { Badge } from '@astryxdesign/core/Badge';
import { Button } from '@astryxdesign/core/Button';
import { HStack } from '@astryxdesign/core/HStack';
import { Icon } from '@astryxdesign/core/Icon';
import { List, ListItem } from '@astryxdesign/core/List';
import { Popover } from '@astryxdesign/core/Popover';
import { ScrollableArea } from '@astryxdesign/core/ScrollableArea';
import { Text } from '@astryxdesign/core/Text';
import { ToggleButton } from '@astryxdesign/core/ToggleButton';
import { VStack } from '@astryxdesign/core/VStack';
import { useEffect, useRef, useState } from 'react';
import type { FieldDefinition, Tag } from '../api/generated/model';
import { PushpinIcon } from '../icons';
import { useFocusIfRemoved } from '../pages/use-focus-if-lost';
import { BuiltInFilterPanel } from './BuiltInFilterPanel';
import { BUILT_IN_FILTERS, builtInFilter, builtInSummary } from './built-in-filters';
import { useLocationOptions } from './use-location-options';
import { archivedButtonSummary, dedupeFieldValues, type FacetButtonSummary } from './facet-options';
import { ARCHIVED_FILTER, TAG_FILTER, fieldFilterId, filtersWithoutButton } from './filter-buttons';
import { ArchivedFacetPanel, FieldPanel, POPOVER_WIDTH, TagFacetPanel } from './FilterButtons';
import { fieldFilterValues, type ItemFilter } from './item-filter';
import { fieldBounds, isNumberField, numberFieldSummary } from './number-range';

/** With more rows than this the list scrolls. */
const SCROLL_THRESHOLD = 10;
const SCROLL_HEIGHT = 360;

interface AllFiltersButtonProps {
  filter: ItemFilter;
  tags: readonly Tag[];
  fields: readonly FieldDefinition[];
  /** The ids of the filters that are buttons. */
  pinned: readonly string[];
  onTogglePin: (id: string) => void;
  onChange: (filter: ItemFilter) => void;
}

/**
 * Opens a list of every filter, each row leading to that filter's panel and having a pin that makes
 * it a button. Counts the filters in use that have no button.
 */
export function AllFiltersButton({
  filter,
  tags,
  fields,
  pinned,
  onTogglePin,
  onChange,
}: AllFiltersButtonProps) {
  const [isOpen, setIsOpen] = useState(false);
  const [openRow, setOpenRow] = useState<string | null>(null);
  const content = useRef<HTMLDivElement>(null);
  const back = useRef<HTMLButtonElement>(null);
  const rows = useRef(new Map<string, HTMLLIElement>());
  const previousRow = useRef<string | null>(null);
  const count = filtersWithoutButton(filter, pinned);
  const locations = useLocationOptions();

  const choices: { id: string; name: string; summary: FacetButtonSummary }[] = [
    ...(tags.length > 0
      ? [{ id: TAG_FILTER, name: 'Tag', summary: countSummary('Tag', filter.tag?.length ?? 0) }]
      : []),
    ...BUILT_IN_FILTERS.map(({ id, name }) => ({
      id,
      name,
      summary: builtInSummary(id, filter, locations),
    })),
    ...fields.map((field) => {
      const exact = dedupeFieldValues(field, fieldFilterValues(filter, field.key));
      return {
        id: fieldFilterId(field.key),
        name: field.name,
        summary: isNumberField(field)
          ? numberFieldSummary(field, exact, fieldBounds(filter, field.key))
          : countSummary(field.name, exact.length),
      };
    }),
    { id: ARCHIVED_FILTER, name: 'Archived', summary: archivedButtonSummary(filter.archived) },
  ];
  const shown = choices.find(({ id }) => id === openRow);
  const field = fields.find(({ key }) => fieldFilterId(key) === openRow);
  const builtIn = builtInFilter(openRow);

  useEffect(() => {
    if (openRow !== null) {
      back.current?.focus();
    } else if (previousRow.current !== null) {
      rows.current.get(previousRow.current)?.querySelector('button')?.focus();
    }
    previousRow.current = openRow;
  }, [openRow]);
  // A panel's Clear button and value tokens go away when used.
  useFocusIfRemoved(back, content);

  const backButton = shown && (
    <Button
      ref={back}
      size="sm"
      variant="ghost"
      label={shown.name}
      aria-label={`${shown.name}, back to all filters`}
      icon={<Icon icon="chevronLeft" size="xsm" />}
      onClick={() => setOpenRow(null)}
    />
  );

  const list = (
    <List density="compact" aria-label="All filters">
      {choices.map(({ id, name, summary }) => {
        const isPinned = pinned.includes(id);
        return (
          <ListItem
            key={id}
            ref={(element) => {
              if (element) {
                rows.current.set(id, element);
              } else {
                rows.current.delete(id);
              }
            }}
            label={summary.label}
            endContent={
              <HStack gap={1} vAlign="center">
                {summary.badgeCount !== undefined && <Badge label={summary.badgeCount} />}
                <Icon icon="chevronRight" size="xsm" color="secondary" />
                <ToggleButton
                  size="sm"
                  isIconOnly
                  label={`Pin ${name}`}
                  icon={<Icon icon={PushpinIcon} size="sm" color="secondary" />}
                  pressedIcon={<Icon icon={PushpinIcon} size="sm" color="accent" />}
                  isPressed={isPinned}
                  onPressedChange={() => onTogglePin(id)}
                />
              </HStack>
            }
            onClick={() => setOpenRow(id)}
          />
        );
      })}
    </List>
  );

  return (
    <Popover
      isOpen={isOpen}
      onOpenChange={(open) => {
        setIsOpen(open);
        if (!open) {
          previousRow.current = null;
          setOpenRow(null);
        }
      }}
      placement="below"
      alignment="start"
      width={POPOVER_WIDTH}
      padding={3}
      presentation="adaptive"
      label={shown ? `Filter by ${shown.name}` : 'All filters'}
      content={
        !isOpen ? null : (
          <VStack ref={content} gap={2}>
            {field !== undefined ? (
              <FieldPanel
                key={field.key}
                field={field}
                filter={filter}
                onChange={onChange}
                headerStart={backButton}
              />
            ) : builtIn !== undefined ? (
              <BuiltInFilterPanel
                key={builtIn.id}
                id={builtIn.id}
                filter={filter}
                onChange={onChange}
                headerStart={backButton}
              />
            ) : shown?.id === TAG_FILTER ? (
              <TagFacetPanel
                filter={filter}
                tags={tags}
                onChange={onChange}
                headerStart={backButton}
              />
            ) : shown?.id === ARCHIVED_FILTER ? (
              <ArchivedFacetPanel filter={filter} onChange={onChange} headerStart={backButton} />
            ) : (
              <>
                <Text type="supporting" color="secondary">
                  Pin to keep as a button
                </Text>
                {choices.length > SCROLL_THRESHOLD ? (
                  <ScrollableArea axis="block" label="Filters" height={SCROLL_HEIGHT}>
                    {/* Room for the focus outline of the first and last row. */}
                    <VStack padding={1}>{list}</VStack>
                  </ScrollableArea>
                ) : (
                  list
                )}
              </>
            )}
          </VStack>
        )
      }
    >
      <Button
        size="sm"
        variant={count > 0 ? 'primary' : 'ghost'}
        label="All filters"
        icon={<Icon icon="funnel" size="sm" />}
        endContent={count > 0 ? <Badge label={count} /> : undefined}
      />
    </Popover>
  );
}

function countSummary(name: string, count: number): FacetButtonSummary {
  return { label: name, badgeCount: count || undefined, isActive: count > 0 };
}
