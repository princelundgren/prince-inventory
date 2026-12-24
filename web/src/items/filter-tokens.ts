import type {
  EnumItem,
  OperatorValue,
  PowerSearchConfig,
  PowerSearchField,
  PowerSearchFilter,
} from '@astryxdesign/core/PowerSearch';
import { ListItemsArchived, type FieldDefinition, type Tag } from '../api/generated/model';
import type { ItemFilter } from './item-filter';

const TAG = 'tag';
const ARCHIVED = 'archived';
/** Keeps a custom field with the key `tag` apart from the tags. */
const CUSTOM = 'custom:';
const OPERATOR = 'is';

const BOOLEAN_VALUES: EnumItem[] = [
  { value: 'true', label: 'Yes' },
  { value: 'false', label: 'No' },
];

/** What the filter bar offers: tags, archived items and every custom field. */
export function filterConfig(tags: Tag[], fields: FieldDefinition[]): PowerSearchConfig {
  const tagValues = tags.map(({ id, name }) => ({ value: String(id), label: name }));
  const archivedValues = [
    { value: ListItemsArchived.include, label: 'included' },
    { value: ListItemsArchived.only, label: 'the only ones shown' },
  ];
  return {
    name: 'Items',
    fields: [
      filterField(TAG, 'Tag', 'is', { type: 'enum', values: tagValues }),
      filterField(ARCHIVED, 'Archived items', 'are', { type: 'enum', values: archivedValues }),
      ...fields.map(customField),
    ],
  };
}

function customField(field: FieldDefinition): PowerSearchField {
  const operator = field.multi_choice ? 'includes' : 'is';
  return {
    ...filterField(CUSTOM + field.key, field.name, operator, customValue(field)),
    description: field.field_type === 'date' ? 'YYYY-MM-DD' : (field.unit ?? undefined),
  };
}

/** Numbers and dates are typed as text, since the API reads the text itself. */
function customValue({ field_type, choices }: FieldDefinition): OperatorValue {
  switch (field_type) {
    case 'boolean':
      return { type: 'enum', values: BOOLEAN_VALUES };
    case 'choice':
      return { type: 'enum', values: choices.map((value) => ({ value, label: value })) };
    case 'text':
    case 'integer':
    case 'float':
    case 'date':
    case 'url':
      return { type: 'string' };
  }
}

function filterField(
  key: string,
  label: string,
  operator: string,
  value: OperatorValue,
): PowerSearchField {
  const isValueOnlyMatchAllowed = value.type === 'enum';
  return {
    key,
    label,
    operators: [{ key: OPERATOR, label: operator, value, isValueOnlyMatchAllowed }],
  };
}

/** The filter as the tokens of the bar. One that the bar does not offer is left out. */
export function tokensOf(filter: ItemFilter, config: PowerSearchConfig): PowerSearchFilter[] {
  const wanted = [
    ...(filter.tag ?? []).map((id) => [TAG, String(id)] as const),
    ...(filter.archived === undefined ? [] : [[ARCHIVED, filter.archived] as const]),
    ...(filter.field ?? []).flatMap((raw) => {
      const end = raw.indexOf('=');
      return end === -1 ? [] : [[CUSTOM + raw.slice(0, end), raw.slice(end + 1)] as const];
    }),
  ];
  return wanted.flatMap(([key, value]): PowerSearchFilter[] => {
    const type = config.fields.find((field) => field.key === key)?.operators[0]?.value;
    if (type?.type === 'string') {
      return [{ field: key, operator: OPERATOR, value: { type: 'string', value } }];
    }
    if (type?.type === 'enum' && type.values.some((offered) => offered.value === value)) {
      return [{ field: key, operator: OPERATOR, value: { type: 'enum', value } }];
    }
    return [];
  });
}

/** The filter with these tokens in place of its tags, fields and archived, from its first page. */
export function withTokens(filter: ItemFilter, tokens: readonly PowerSearchFilter[]): ItemFilter {
  const values = tokens.flatMap(({ field, value }) =>
    value.type === 'string' || value.type === 'enum' ? [[field, value.value] as const] : [],
  );
  const archived = values.findLast(([key]) => key === ARCHIVED)?.[1];
  return {
    ...filter,
    tag: values.filter(([key]) => key === TAG).map(([, id]) => Number(id)),
    field: values
      .filter(([key]) => key.startsWith(CUSTOM))
      .map(([key, value]) => `${key.slice(CUSTOM.length)}=${value}`),
    archived: Object.values(ListItemsArchived).find((offered) => offered === archived),
    offset: undefined,
  };
}
