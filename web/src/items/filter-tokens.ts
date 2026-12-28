import type {
  EnumItem,
  OperatorValue,
  PowerSearchConfig,
  PowerSearchField,
  PowerSearchFilter,
} from '@astryxdesign/core/PowerSearch';
import type { SearchSource } from '@astryxdesign/core/Typeahead';
import {
  ListItemsArchived,
  type FieldDefinition,
  type FieldValueCount,
  type Tag,
} from '../api/generated/model';
import { withTags, type ItemFilter } from './item-filter';

export const SEARCH_FIELD_KEY = 'q';
const TAG = 'tag';
const ARCHIVED = 'archived';
/** Keeps a custom field with the key `tag` or `q` apart from the built-in keys. */
const CUSTOM = 'custom:';
const OPERATOR = 'is';
const SEARCH_OPERATOR = 'contains';

const BOOLEAN_VALUES: EnumItem[] = [
  { value: 'true', label: 'Yes' },
  { value: 'false', label: 'No' },
];

/**
 * Lazy `SearchSource` backed by `GET /api/v1/fields/item/{key}/values`.
 * Preserves server frequency order within each match tier (exact -> prefix -> word -> substring).
 */
export function createFieldValueSearchSource(
  loadValues: () => Promise<readonly FieldValueCount[]>,
): SearchSource {
  return {
    async bootstrap() {
      try {
        const values = await loadValues();
        return values.map(({ value }) => ({ id: value, label: value }));
      } catch {
        return [];
      }
    },
    async search(query) {
      const needle = query.trim().toLowerCase();
      if (needle === '') {
        return [];
      }
      try {
        const values = await loadValues();
        const wordBoundary = new RegExp(`(?:^|[\\s\\p{P}])${escapeRegex(needle)}`, 'u');
        return values
          .filter(({ value }) => value.toLowerCase().includes(needle))
          .sort(
            (a, b) =>
              matchRank(a.value, needle, wordBoundary) - matchRank(b.value, needle, wordBoundary),
          )
          .map(({ value }) => ({ id: value, label: value }));
      } catch {
        return [];
      }
    },
  };
}

function matchRank(value: string, lowerNeedle: string, wordBoundary: RegExp): number {
  const lower = value.toLowerCase();
  if (lower === lowerNeedle) {
    return 0;
  }
  if (lower.startsWith(lowerNeedle)) {
    return 1;
  }
  if (wordBoundary.test(lower)) {
    return 2;
  }
  return 3;
}

function escapeRegex(text: string): string {
  return text.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
}

/** What the unified search and filter bar offers: full-text search, tags, archived, and custom fields. */
export function filterConfig(
  tags: Tag[],
  fields: FieldDefinition[],
  fieldValueSources?: Readonly<Record<string, SearchSource>>,
): PowerSearchConfig {
  const tagValues = tags.map(({ id, name }) => ({ value: String(id), label: name }));
  const archivedValues = [
    { value: ListItemsArchived.include, label: 'included' },
    { value: ListItemsArchived.only, label: 'the only ones shown' },
  ];
  return {
    name: 'Items',
    contentSearchFieldKey: SEARCH_FIELD_KEY,
    fields: [
      {
        key: SEARCH_FIELD_KEY,
        label: 'Search',
        operators: [
          {
            key: SEARCH_OPERATOR,
            label: 'has the words',
            value: { type: 'string' },
            isValueOnlyMatchAllowed: false,
          },
        ],
      },
      filterField(TAG, 'Tag', 'is', { type: 'enum_list', values: tagValues }, true),
      filterField(
        ARCHIVED,
        'Archived items',
        'are',
        { type: 'enum', values: archivedValues },
        false,
      ),
      ...fields.map((field) => customField(field, fieldValueSources?.[field.key])),
    ],
  };
}

function customField(field: FieldDefinition, searchSource?: SearchSource): PowerSearchField {
  const operator = field.multi_choice ? 'includes' : 'is';
  const value = customValue(field, searchSource);
  const allowValueOnly =
    value.type === 'enum_list' ||
    (value.type === 'string_list' && value.searchSource !== undefined);
  return {
    ...filterField(CUSTOM + field.key, field.name, operator, value, allowValueOnly),
    description: field.field_type === 'date' ? 'YYYY-MM-DD' : (field.unit ?? undefined),
  };
}

/** Numbers and dates are typed as text, since the API reads the text itself. */
function customValue(
  { field_type, choices }: FieldDefinition,
  searchSource?: SearchSource,
): OperatorValue {
  switch (field_type) {
    case 'boolean':
      return { type: 'enum_list', values: BOOLEAN_VALUES };
    case 'choice':
      return { type: 'enum_list', values: choices.map((value) => ({ value, label: value })) };
    case 'text':
      return searchSource !== undefined
        ? { type: 'string_list', searchSource, isArbitraryStringAllowed: false }
        : { type: 'string_list' };
    case 'integer':
    case 'float':
    case 'date':
    case 'url':
      return { type: 'string_list' };
  }
}

function filterField(
  key: string,
  label: string,
  operator: string,
  value: OperatorValue,
  isValueOnlyMatchAllowed: boolean,
): PowerSearchField {
  return {
    key,
    label,
    operators: [{ key: OPERATOR, label: operator, value, isValueOnlyMatchAllowed }],
  };
}

/** The filter as the tokens of the bar. Values the bar does not offer are left out. */
export function tokensOf(filter: ItemFilter, config: PowerSearchConfig): PowerSearchFilter[] {
  const tokens: PowerSearchFilter[] = [];

  const q = filter.q?.trim();
  if (q) {
    tokens.push({
      field: SEARCH_FIELD_KEY,
      operator: SEARCH_OPERATOR,
      value: { type: 'string', value: q },
    });
  }

  const tagType = operatorValueOf(config, TAG);
  if (tagType?.type === 'enum_list' && filter.tag && filter.tag.length > 0) {
    const offered = new Set(tagType.values.map((item) => item.value));
    const valid = uniqueStrings(filter.tag.map(String).filter((id) => offered.has(id)));
    if (valid.length > 0) {
      tokens.push({ field: TAG, operator: OPERATOR, value: { type: 'enum_list', value: valid } });
    }
  }

  const archivedType = operatorValueOf(config, ARCHIVED);
  if (
    filter.archived !== undefined &&
    archivedType?.type === 'enum' &&
    archivedType.values.some((offered) => offered.value === filter.archived)
  ) {
    tokens.push({
      field: ARCHIVED,
      operator: OPERATOR,
      value: { type: 'enum', value: filter.archived },
    });
  }

  const groupedFields = new Map<string, string[]>();
  for (const raw of filter.field ?? []) {
    const end = raw.indexOf('=');
    if (end <= 0) {
      continue;
    }
    const key = CUSTOM + raw.slice(0, end);
    const val = raw.slice(end + 1);
    const list = groupedFields.get(key) ?? [];
    if (!list.includes(val)) {
      list.push(val);
    }
    groupedFields.set(key, list);
  }

  for (const [key, values] of groupedFields.entries()) {
    const type = operatorValueOf(config, key);
    if (type?.type === 'enum_list') {
      const offered = new Set(type.values.map((item) => item.value));
      const valid = values.filter((v) => offered.has(v));
      if (valid.length > 0) {
        tokens.push({ field: key, operator: OPERATOR, value: { type: 'enum_list', value: valid } });
      }
    } else if (type?.type === 'string_list') {
      if (values.length > 0) {
        tokens.push({
          field: key,
          operator: OPERATOR,
          value: { type: 'string_list', value: values },
        });
      }
    }
  }

  return tokens;
}

/** The filter with these tokens in place of search, tags, fields and archived, from page 1. */
export function withTokens(filter: ItemFilter, tokens: readonly PowerSearchFilter[]): ItemFilter {
  const searchTerms: string[] = [];
  const nextTags: number[] = [];
  const nextFields: string[] = [];
  let archivedRaw: string | undefined;

  for (const { field, value } of tokens) {
    if (field === SEARCH_FIELD_KEY) {
      for (const text of extractStrings(value)) {
        const trimmed = text.trim();
        if (trimmed !== '') {
          searchTerms.push(trimmed);
        }
      }
    } else if (field === TAG) {
      for (const rawId of extractStrings(value)) {
        const id = Number(rawId);
        if (Number.isSafeInteger(id) && !nextTags.includes(id)) {
          nextTags.push(id);
        }
      }
    } else if (field === ARCHIVED) {
      const last = extractStrings(value).at(-1);
      if (last !== undefined) {
        archivedRaw = last;
      }
    } else if (field.startsWith(CUSTOM)) {
      const fieldKey = field.slice(CUSTOM.length);
      for (const val of extractStrings(value)) {
        const entry = `${fieldKey}=${val}`;
        if (!nextFields.includes(entry)) {
          nextFields.push(entry);
        }
      }
    }
  }

  return {
    ...withTags(filter, nextTags),
    q: searchTerms.length > 0 ? searchTerms.join(' ') : undefined,
    field: nextFields.length > 0 ? nextFields : undefined,
    archived: Object.values(ListItemsArchived).find((offered) => offered === archivedRaw),
  };
}

/**
 * Applies token edits from `PowerSearch` while preserving tag or custom-field URL filters whose
 * backing query has not loaded yet (so editing text before facets load does not drop them).
 */
export function withLoadedTokens(
  filter: ItemFilter,
  tokens: readonly PowerSearchFilter[],
  loaded: { tags: boolean; fields: boolean },
): ItemFilter {
  return {
    ...withTokens(filter, tokens),
    ...(!loaded.tags && { tag: filter.tag, tag_mode: filter.tag_mode }),
    ...(!loaded.fields && { field: filter.field }),
  };
}

function operatorValueOf(config: PowerSearchConfig, fieldKey: string): OperatorValue | undefined {
  return config.fields.find((field) => field.key === fieldKey)?.operators[0]?.value;
}

function extractStrings(value: PowerSearchFilter['value']): string[] {
  if (value.type === 'string' || value.type === 'enum') {
    return [value.value];
  }
  if (value.type === 'string_list' || value.type === 'enum_list') {
    return [...value.value];
  }
  return [];
}

function uniqueStrings(values: readonly string[]): string[] {
  return [...new Set(values)];
}
