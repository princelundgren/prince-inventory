import { Badge } from '@astryxdesign/core/Badge';
import { Button } from '@astryxdesign/core/Button';
import { Center } from '@astryxdesign/core/Center';
import { CheckboxInput } from '@astryxdesign/core/CheckboxInput';
import { Divider } from '@astryxdesign/core/Divider';
import { HStack } from '@astryxdesign/core/HStack';
import { Icon } from '@astryxdesign/core/Icon';
import { Popover } from '@astryxdesign/core/Popover';
import { RadioList, RadioListItem } from '@astryxdesign/core/RadioList';
import { ScrollableArea } from '@astryxdesign/core/ScrollableArea';
import { Spinner } from '@astryxdesign/core/Spinner';
import { StackItem } from '@astryxdesign/core/Stack';
import { Text } from '@astryxdesign/core/Text';
import { TextInput } from '@astryxdesign/core/TextInput';
import { VStack } from '@astryxdesign/core/VStack';
import { useQuery } from '@tanstack/react-query';
import { useMemo, useState, type ReactNode } from 'react';
import { ListItemsArchived, type FieldDefinition, type Tag } from '../api/generated/model';
import { scopedFieldValuesQuery } from '../fields/fields-query';
import { tagCountsQuery } from '../tags/tags-query';
import {
  archivedButtonSummary,
  dedupeFieldValues,
  disjunctiveFilterParams,
  facetButtonSummary,
  formatFacetValueLabel,
  limitFacetRows,
  mergeFieldFacetOptions,
  mergeTagFacetOptions,
  organizeFacetOptions,
  toggleSelection,
  type FacetButtonSummary,
  type FacetOption,
} from './facet-options';
import { AllFiltersButton } from './AllFiltersButton';
import { BuiltInFilterPanel } from './BuiltInFilterPanel';
import { builtInFilter, builtInSummary, type BuiltInFilterId } from './built-in-filters';
import { useLocationOptions } from './use-location-options';
import { ARCHIVED_FILTER, TAG_FILTER, fieldFilterId } from './filter-buttons';
import {
  MAX_FILTER_VALUES,
  fieldFilterValues,
  withFieldValues,
  withTags,
  type ItemFilter,
} from './item-filter';
import { fieldBounds, isNumberField, numberFieldSummary } from './number-range';
import { NumberRangePanel } from './NumberRangePanel';

/** The width of a filter popover. */
export const POPOVER_WIDTH = 280;
const SCROLL_THRESHOLD = 8;
const SCROLL_HEIGHT = 280;
const MAX_ROWS = 100;

interface FilterButtonsProps {
  filter: ItemFilter;
  tags: readonly Tag[];
  fields: readonly FieldDefinition[];
  /** The ids of the filters that are buttons, in their order. */
  pinned: readonly string[];
  onTogglePin: (id: string) => void;
  onChange: (filter: ItemFilter) => void;
}

/** The pinned filters' buttons and **All filters**, as items of the row around them. */
export function FilterButtons({
  filter,
  tags,
  fields,
  pinned,
  onTogglePin,
  onChange,
}: FilterButtonsProps) {
  return (
    <>
      {pinned.map((id) => {
        if (id === TAG_FILTER) {
          return (
            tags.length > 0 && (
              <TagFilterButton key={id} filter={filter} tags={tags} onChange={onChange} />
            )
          );
        }
        if (id === ARCHIVED_FILTER) {
          return <ArchivedFilterButton key={id} filter={filter} onChange={onChange} />;
        }
        const builtIn = builtInFilter(id);
        if (builtIn !== undefined) {
          return (
            <BuiltInFilterButton
              key={id}
              {...builtIn}
              filter={filter}
              onChange={onChange}
            />
          );
        }
        const field = fields.find(({ key }) => fieldFilterId(key) === id);
        return (
          field && (
            <FieldFilterButton key={id} field={field} filter={filter} onChange={onChange} />
          )
        );
      })}
      <AllFiltersButton
        filter={filter}
        tags={tags}
        fields={fields}
        pinned={pinned}
        onTogglePin={onTogglePin}
        onChange={onChange}
      />
    </>
  );
}

function FacetTriggerButton({ summary }: { summary: FacetButtonSummary }) {
  return (
    <Button
      size="sm"
      variant={summary.isActive ? 'primary' : 'secondary'}
      label={summary.label}
      endContent={
        <HStack gap={1} vAlign="center">
          {summary.badgeCount !== undefined && <Badge label={summary.badgeCount} />}
          <Icon icon="chevronDown" size="xsm" />
        </HStack>
      }
    />
  );
}

function BuiltInFilterButton({
  id,
  name,
  filter,
  onChange,
}: {
  id: BuiltInFilterId;
  name: string;
  filter: ItemFilter;
  onChange: (filter: ItemFilter) => void;
}) {
  const [isOpen, setIsOpen] = useState(false);
  const locations = useLocationOptions();
  const summary = builtInSummary(id, filter, locations);

  return (
    <Popover
      isOpen={isOpen}
      onOpenChange={setIsOpen}
      placement="below"
      alignment="start"
      width={POPOVER_WIDTH}
      padding={3}
      presentation="adaptive"
      label={`Filter by ${name}`}
      content={
        isOpen ? <BuiltInFilterPanel id={id} filter={filter} onChange={onChange} /> : null
      }
    >
      <FacetTriggerButton summary={summary} />
    </Popover>
  );
}

interface TagFilterButtonProps {
  filter: ItemFilter;
  tags: readonly Tag[];
  onChange: (filter: ItemFilter) => void;
}

function TagFilterButton({ filter, tags, onChange }: TagFilterButtonProps) {
  const [isOpen, setIsOpen] = useState(false);
  const selectedIds = useMemo(() => [...new Set(filter.tag ?? [])], [filter.tag]);
  const tagNameById = useMemo(() => new Map(tags.map((t) => [t.id, t.name])), [tags]);
  const selectedLabels = selectedIds
    .map((id) => tagNameById.get(id))
    .filter((name): name is string => name !== undefined);
  const summary = facetButtonSummary('Tag', selectedLabels);

  return (
    <Popover
      isOpen={isOpen}
      onOpenChange={setIsOpen}
      placement="below"
      alignment="start"
      width={POPOVER_WIDTH}
      padding={3}
      presentation="adaptive"
      label="Filter by tag"
      content={
        isOpen ? (
          <TagFacetPanel filter={filter} tags={tags} onChange={onChange} />
        ) : null
      }
    >
      <FacetTriggerButton summary={summary} />
    </Popover>
  );
}

/** The tags to filter by, with how many items each would leave. */
export function TagFacetPanel({
  filter,
  tags,
  onChange,
  headerStart,
}: TagFilterButtonProps & { headerStart?: ReactNode }) {
  const selectedIds = useMemo(() => [...new Set(filter.tag ?? [])], [filter.tag]);
  const selectedValues = useMemo(() => selectedIds.map(String), [selectedIds]);
  const params = useMemo(() => disjunctiveFilterParams(filter, { kind: 'tag' }), [filter]);
  const counts = useQuery(tagCountsQuery(params));
  const options = useMemo(
    () => mergeTagFacetOptions(counts.data ?? [], tags, selectedIds),
    [counts.data, tags, selectedIds],
  );

  return (
    <FacetOptionList
      name="Tag"
      options={options}
      selected={selectedValues}
      isFull={selectedIds.length >= MAX_FILTER_VALUES}
      limitMessage={`At most ${MAX_FILTER_VALUES} tags can be chosen.`}
      isPending={counts.isPending}
      isError={counts.isLoadingError}
      headerStart={headerStart}
      onToggle={(value) => {
        const id = Number(value);
        onChange(withTags(filter, toggleSelection(selectedIds, id)));
      }}
      onClear={() => onChange(withTags(filter, []))}
    />
  );
}

interface FieldFilterButtonProps {
  field: FieldDefinition;
  filter: ItemFilter;
  onChange: (filter: ItemFilter) => void;
}

function FieldFilterButton({ field, filter, onChange }: FieldFilterButtonProps) {
  const [isOpen, setIsOpen] = useState(false);
  const selected = dedupeFieldValues(field, fieldFilterValues(filter, field.key));
  const selectedLabels = selected.map((raw) => formatFacetValueLabel(field, raw));
  const summary = isNumberField(field)
    ? numberFieldSummary(field, selected, fieldBounds(filter, field.key))
    : facetButtonSummary(field.name, selectedLabels);

  return (
    <Popover
      isOpen={isOpen}
      onOpenChange={setIsOpen}
      placement="below"
      alignment="start"
      width={POPOVER_WIDTH}
      padding={3}
      presentation="adaptive"
      label={`Filter by ${field.name}`}
      content={
        isOpen ? (
          <FieldPanel field={field} filter={filter} onChange={onChange} />
        ) : null
      }
    >
      <FacetTriggerButton summary={summary} />
    </Popover>
  );
}

function FieldFacetPanel({
  field,
  filter,
  onChange,
  headerStart,
}: FieldFilterButtonProps & { headerStart?: ReactNode }) {
  const selected = useMemo(
    () => dedupeFieldValues(field, fieldFilterValues(filter, field.key)),
    [filter, field],
  );
  const params = useMemo(
    () => disjunctiveFilterParams(filter, { kind: 'field', key: field.key }),
    [filter, field.key],
  );
  const counts = useQuery(scopedFieldValuesQuery(field.key, params));
  const options = useMemo(
    () => mergeFieldFacetOptions(field, counts.data ?? [], selected),
    [field, counts.data, selected],
  );

  return (
    <FacetOptionList
      name={field.name}
      options={options}
      selected={selected}
      isFull={(filter.field?.length ?? 0) >= MAX_FILTER_VALUES}
      limitMessage={`At most ${MAX_FILTER_VALUES} field values can be chosen, counting all fields.`}
      isPending={counts.isPending}
      isError={counts.isLoadingError}
      headerStart={headerStart}
      onToggle={(value) => onChange(withFieldValues(filter, field.key, toggleSelection(selected, value)))}
      onClear={() => onChange(withFieldValues(filter, field.key, []))}
    />
  );
}

interface ArchivedFilterButtonProps {
  filter: ItemFilter;
  onChange: (filter: ItemFilter) => void;
}

function ArchivedFilterButton({ filter, onChange }: ArchivedFilterButtonProps) {
  const [isOpen, setIsOpen] = useState(false);
  const summary = archivedButtonSummary(filter.archived);

  return (
    <Popover
      isOpen={isOpen}
      onOpenChange={setIsOpen}
      placement="below"
      alignment="start"
      width={POPOVER_WIDTH}
      padding={3}
      presentation="adaptive"
      label="Filter archived items"
      content={
        <ArchivedFacetPanel filter={filter} onChange={onChange} onDone={() => setIsOpen(false)} />
      }
    >
      <FacetTriggerButton summary={summary} />
    </Popover>
  );
}

/** Whether archived items are hidden, included or shown alone. `onDone` is called on a choice. */
export function ArchivedFacetPanel({
  filter,
  onChange,
  onDone,
  headerStart,
}: ArchivedFilterButtonProps & { onDone?: () => void; headerStart?: ReactNode }) {
  return (
    <VStack gap={2}>
      {(headerStart !== undefined || archivedButtonSummary(filter.archived).isActive) && (
        <HStack hAlign={headerStart === undefined ? 'end' : 'between'} vAlign="center">
          {headerStart}
          {archivedButtonSummary(filter.archived).isActive && (
            <Button
              size="sm"
              variant="ghost"
              label="Clear"
              onClick={() => {
                onChange({ ...filter, archived: undefined, offset: undefined });
                onDone?.();
              }}
            />
          )}
        </HStack>
      )}
      <RadioList
        label="Archived items"
        isLabelHidden
        size="sm"
        value={filter.archived ?? ListItemsArchived.exclude}
        onChange={(value) => {
          const next =
            value === ListItemsArchived.exclude ? undefined : (value as ListItemsArchived);
          onChange({ ...filter, archived: next, offset: undefined });
          onDone?.();
        }}
      >
        <RadioListItem value={ListItemsArchived.exclude} label="Hide archived" />
        <RadioListItem value={ListItemsArchived.include} label="Include archived" />
        <RadioListItem value={ListItemsArchived.only} label="Only archived" />
      </RadioList>
    </VStack>
  );
}

/** The filter of one field: a number range or a list of values. */
export function FieldPanel(props: FieldFilterButtonProps & { headerStart?: ReactNode }) {
  return isNumberField(props.field) ? (
    <NumberRangePanel {...props} />
  ) : (
    <FieldFacetPanel {...props} />
  );
}

interface FacetOptionListProps {
  name: string;
  options: readonly FacetOption[];
  selected: readonly string[];
  isFull: boolean;
  limitMessage: string;
  isPending: boolean;
  isError: boolean;
  headerStart?: ReactNode;
  onToggle: (value: string) => void;
  onClear: () => void;
}

function FacetOptionList({
  name,
  options,
  selected,
  isFull,
  limitMessage,
  isPending,
  isError,
  headerStart,
  onToggle,
  onClear,
}: FacetOptionListProps) {
  const [query, setQuery] = useState('');
  const selectedSet = useMemo(() => new Set(selected), [selected]);
  const { top, all } = useMemo(() => organizeFacetOptions(options, query), [options, query]);
  const { visible: visibleAll, hiddenCount } = useMemo(
    () => limitFacetRows(all, selectedSet, MAX_ROWS),
    [all, selectedSet],
  );
  const totalRows = top.length + visibleAll.length;

  const renderRow = (option: FacetOption, keyPrefix: string) => (
    <HStack key={`${keyPrefix}:${option.value}`} gap={2} hAlign="between" vAlign="center">
      <StackItem size="fill">
        <CheckboxInput
          size="sm"
          label={option.label}
          value={selectedSet.has(option.value)}
          isDisabled={isFull && !selectedSet.has(option.value)}
          onChange={() => onToggle(option.value)}
        />
      </StackItem>
      <Text type="supporting" color="secondary">
        {option.count}
      </Text>
    </HStack>
  );

  const listContent = (
    <VStack gap={1}>
      {top.length > 0 && (
        <>
          {top.map((option) => renderRow(option, 'top'))}
          <Divider label="A–Z" />
        </>
      )}
      {visibleAll.map((option) => renderRow(option, 'all'))}
      {hiddenCount > 0 && (
        <Text type="supporting" color="secondary">
          {query.trim() === ''
            ? `${hiddenCount} more, search to find them`
            : `${hiddenCount} more, type more to narrow the list`}
        </Text>
      )}
    </VStack>
  );

  return (
    <VStack gap={2}>
      {(headerStart !== undefined || selected.length > 0) && (
        <HStack hAlign="between" vAlign="center" gap={2}>
          {headerStart ?? (
            <Text type="supporting" color="secondary">
              {selected.length} selected
            </Text>
          )}
          {selected.length > 0 && (
            <Button size="sm" variant="ghost" label="Clear" onClick={onClear} />
          )}
        </HStack>
      )}
      <TextInput
        size="sm"
        label={`Filter ${name}`}
        isLabelHidden
        placeholder={`Filter ${name}…`}
        startIcon="search"
        hasClear
        width="100%"
        value={query}
        onChange={setQuery}
      />
      {isFull && (
        <Text type="supporting" color="secondary">
          {limitMessage}
        </Text>
      )}
      {isPending ? (
        <Center padding={4}>
          <Spinner size="sm" />
        </Center>
      ) : isError ? (
        <Text type="supporting" color="secondary">
          Could not load options.
        </Text>
      ) : totalRows === 0 ? (
        <Text type="supporting" color="secondary">
          {query.trim() === '' ? 'No values for the current filters' : 'No matching options'}
        </Text>
      ) : totalRows > SCROLL_THRESHOLD ? (
        <ScrollableArea axis="block" label={`${name} options`} height={SCROLL_HEIGHT}>
          {listContent}
        </ScrollableArea>
      ) : (
        listContent
      )}
    </VStack>
  );
}
