import { expect, test } from 'vitest';
import type { FieldDefinition } from '../api/generated/model';
import { movedKeys } from './field-order';

const fields = ['a', 'b', 'c'].map(
  (key): FieldDefinition => ({
    entity_type: 'item',
    key,
    name: key,
    field_type: 'text',
    unit: null,
    default_value: null,
    choices: [],
    multi_choice: false,
    sort_order: 0,
  }),
);

test('moves a field one place, keeping the others in order', () => {
  expect(movedKeys(fields, 2, -1)).toEqual(['a', 'c', 'b']);
  expect(movedKeys(fields, 0, 1)).toEqual(['b', 'a', 'c']);
});
