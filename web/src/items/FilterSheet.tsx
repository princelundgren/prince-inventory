import { Badge } from '@astryxdesign/core/Badge';
import { BottomSheet } from '@astryxdesign/core/BottomSheet';
import { Button } from '@astryxdesign/core/Button';
import { HStack } from '@astryxdesign/core/HStack';
import { Icon } from '@astryxdesign/core/Icon';
import { IconButton } from '@astryxdesign/core/IconButton';
import { List, ListItem } from '@astryxdesign/core/List';
import { StackItem } from '@astryxdesign/core/Stack';
import { Heading, Text } from '@astryxdesign/core/Text';
import { VStack } from '@astryxdesign/core/VStack';
import { useEffect, useRef, useState } from 'react';
import type { FieldDefinition, Tag } from '../api/generated/model';
import { useFocusIfRemoved } from '../pages/use-focus-if-lost';
import { BuiltInFilterPanel } from './BuiltInFilterPanel';
import { BUILT_IN_FILTERS, builtInChosen, builtInFilter } from './built-in-filters';
import { useLocationOptions } from './use-location-options';
import { archivedButtonSummary, dedupeFieldValues, formatFacetValueLabel } from './facet-options';
import { ArchivedFacetPanel, FieldPanel, TagFacetPanel } from './FilterButtons';
import { ARCHIVED_FILTER, TAG_FILTER, fieldFilterId } from './filter-buttons';
import { filtersInUse, showItemsLabel, withoutFilters } from './filter-sheet';
import { fieldFilterValues, type ItemFilter } from './item-filter';
import { fieldBounds, isNumberField, numberFieldChoices } from './number-range';

interface FilterSheetProps {
  filter: ItemFilter;
  tags: readonly Tag[];
  fields: readonly FieldDefinition[];
  /** How many items the list has, `undefined` while unknown. */
  total: number | undefined;
  isDisabled: boolean;
  onChange: (filter: ItemFilter) => void;
}

/**
 * The button that stands for the row of filter buttons in a narrow window, and the sheet it opens:
 * a list of the filters, each row replacing the list with that filter's panel.
 */
export function FilterSheet({
  filter,
  tags,
  fields,
  total,
  isDisabled,
  onChange,
}: FilterSheetProps) {
  const [isOpen, setIsOpen] = useState(false);
  const [openRow, setOpenRow] = useState<string | null>(null);
  // Remounts the panel, to drop text typed in it that was never applied.
  const [clearCount, setClearCount] = useState(0);
  const button = useRef<HTMLButtonElement>(null);
  const content = useRef<HTMLDivElement>(null);
  const back = useRef<HTMLButtonElement>(null);
  const rows = useRef(new Map<string, HTMLLIElement>());
  const previousRow = useRef<string | null>(null);

  const field = fields.find(({ key }) => fieldFilterId(key) === openRow);
  const builtIn = builtInFilter(openRow);
  const shownRow =
    field !== undefined ||
    builtIn !== undefined ||
    openRow === TAG_FILTER ||
    openRow === ARCHIVED_FILTER
      ? openRow
      : null;
  const title =
    field?.name ??
    builtIn?.name ??
    (shownRow === TAG_FILTER ? 'Tag' : shownRow ? 'Archived' : 'Filters');
  const locations = useLocationOptions();
  const count = filtersInUse(filter);

  useEffect(() => {
    if (shownRow !== null) {
      back.current?.focus();
    } else if (previousRow.current !== null) {
      rows.current.get(previousRow.current)?.querySelector('button')?.focus();
    }
    previousRow.current = shownRow;
  }, [shownRow]);
  // A panel's Clear button and value tokens go away when used.
  useFocusIfRemoved(back, content);

  const open = () => {
    previousRow.current = null;
    setOpenRow(null);
    setIsOpen(true);
  };

  const row = (id: string, label: string, chosen: string) => (
    <ListItem
      key={id}
      ref={(element) => {
        if (element) {
          rows.current.set(id, element);
        }
      }}
      label={label}
      endContent={
        <HStack gap={2} vAlign="center">
          {chosen !== '' && (
            <Text type="supporting" color="accent" maxLines={1} style={{ maxWidth: '50vw' }}>
              {chosen}
            </Text>
          )}
          <Icon icon="chevronRight" size="sm" color="secondary" />
        </HStack>
      }
      onClick={() => setOpenRow(id)}
    />
  );

  const tagNames = tags.filter(({ id }) => filter.tag?.includes(id)).map(({ name }) => name);
  const archived = archivedButtonSummary(filter.archived);

  return (
    <>
      <HStack style={{ position: 'relative' }}>
        <IconButton
          ref={button}
          label={count === 0 ? 'Filters' : `Filters, ${count} in use`}
          icon={<Icon icon="funnel" />}
          variant={count === 0 ? 'secondary' : 'primary'}
          isDisabled={isDisabled}
          aria-haspopup="dialog"
          onClick={open}
        />
        {count > 0 && (
          <Badge
            label={count}
            variant="purple"
            aria-hidden="true"
            style={{
              position: 'absolute',
              top: 'calc(-1 * var(--spacing-2))',
              insetInlineEnd: 'calc(-1 * var(--spacing-2))',
              pointerEvents: 'none',
            }}
          />
        )}
      </HStack>
      <BottomSheet
        isOpen={isOpen}
        onOpenChange={setIsOpen}
        label="Filters"
        // Tall keeps the panels' inputs above a phone's keyboard.
        height="tall"
        finalFocusRef={button}
      >
        <VStack ref={content} gap={3} style={{ minHeight: '100%' }}>
          <HStack gap={2} vAlign="center">
            {shownRow !== null && (
              <IconButton
                ref={back}
                label="Back to filters"
                icon={<Icon icon="chevronLeft" />}
                variant="ghost"
                onClick={() => setOpenRow(null)}
              />
            )}
            <StackItem size="fill">
              <Heading level={2}>{title}</Heading>
            </StackItem>
            <IconButton
              label="Close"
              icon={<Icon icon="close" />}
              variant="ghost"
              onClick={() => setIsOpen(false)}
            />
          </HStack>
          <StackItem size="fill">
            {shownRow === null ? (
              <List hasDividers density="spacious" edge="outset">
                {tags.length > 0 && row(TAG_FILTER, 'Tag', tagNames.join(', '))}
                {BUILT_IN_FILTERS.map(({ id, name }) =>
                  row(id, name, builtInChosen(id, filter, locations)),
                )}
                {fields.map((one) => row(fieldFilterId(one.key), one.name, chosenText(filter, one)))}
                {row(
                  ARCHIVED_FILTER,
                  'Archived',
                  archived.isActive ? (filter.archived === 'only' ? 'Only' : 'Included') : '',
                )}
              </List>
            ) : field !== undefined ? (
              <FieldPanel
                key={`${field.key}:${clearCount}`}
                field={field}
                filter={filter}
                onChange={onChange}
              />
            ) : builtIn !== undefined ? (
              <BuiltInFilterPanel
                key={`${builtIn.id}:${clearCount}`}
                id={builtIn.id}
                filter={filter}
                onChange={onChange}
              />
            ) : shownRow === TAG_FILTER ? (
              <TagFacetPanel key={clearCount} filter={filter} tags={tags} onChange={onChange} />
            ) : (
              <ArchivedFacetPanel filter={filter} onChange={onChange} />
            )}
          </StackItem>
          <HStack
            gap={2}
            paddingBlock={3}
            style={{
              position: 'sticky',
              bottom: 0,
              // Above the layers that inputs have of their own.
              zIndex: 1,
              backgroundColor: 'var(--color-background-surface)',
              borderTop: 'var(--border-width) solid var(--color-border)',
            }}
          >
            <Button
              label="Clear all"
              isDisabled={count === 0}
              // Keeps the focus in an input, whose blur would apply its text before the click.
              onMouseDown={(event) => event.preventDefault()}
              onClick={() => {
                // aria-disabled buttons still take clicks from some assistive technology.
                if (count > 0) {
                  setClearCount(clearCount + 1);
                  onChange(withoutFilters(filter));
                }
              }}
            />
            <StackItem size="fill">
              <Button
                width="100%"
                variant="primary"
                label={showItemsLabel(total)}
                onClick={() => setIsOpen(false)}
              />
            </StackItem>
          </HStack>
        </VStack>
      </BottomSheet>
    </>
  );
}

/** What a field's row shows as chosen, empty for nothing. */
function chosenText(filter: ItemFilter, field: FieldDefinition): string {
  const exact = dedupeFieldValues(field, fieldFilterValues(filter, field.key));
  if (!isNumberField(field)) {
    return exact.map((raw) => formatFacetValueLabel(field, raw)).join(', ');
  }
  const unit = field.unit ? ` ${field.unit}` : '';
  return numberFieldChoices(exact, fieldBounds(filter, field.key))
    .map((choice) => choice + unit)
    .join(', ');
}
