import { MetadataList, MetadataListItem } from '@astryxdesign/core/MetadataList';
import type { shownFields } from '../fields/field-values';
import { FieldValue } from '../fields/FieldValue';

/** The custom field values of a record in two columns, and nothing when it has none. */
export function RecordFields({ values }: { values: ReturnType<typeof shownFields> }) {
  if (values.length === 0) {
    return null;
  }
  return (
    <MetadataList columns={2} label={{ position: 'top' }}>
      {values.map(({ key, name, value }) => (
        <MetadataListItem key={key} label={name}>
          <FieldValue value={value} />
        </MetadataListItem>
      ))}
    </MetadataList>
  );
}
