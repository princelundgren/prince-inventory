import type { FieldType } from '../api/generated/model';

export const TYPE_NAMES: Record<FieldType, string> = {
  text: 'Text',
  integer: 'Whole number',
  float: 'Number',
  boolean: 'Yes or no',
  date: 'Date',
  url: 'Web address',
  choice: 'Choice',
};
