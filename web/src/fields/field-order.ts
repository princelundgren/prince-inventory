import type { FieldDefinition } from '../api/generated/model';

/** The keys with this field one place up (`-1`) or down (`1`). */
export function movedKeys(fields: FieldDefinition[], index: number, by: -1 | 1): string[] {
  const keys = fields.map(({ key }) => key);
  const [moved] = keys.splice(index, 1);
  return moved === undefined ? keys : keys.toSpliced(index + by, 0, moved);
}
