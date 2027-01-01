import { HStack } from '@astryxdesign/core/HStack';
import { Link } from '@astryxdesign/core/Link';
import { Text } from '@astryxdesign/core/Text';
import { Token } from '@astryxdesign/core/Token';
import type { ShownValue } from './field-values';

export function FieldValue({ value }: { value: ShownValue }) {
  switch (value.kind) {
    case 'text':
      return (
        <Text weight="semibold" style={{ whiteSpace: 'pre-line' }}>
          {value.text}
        </Text>
      );
    case 'link':
      return (
        <Link href={value.url} isExternalLink>
          {value.url}
        </Link>
      );
    case 'choices':
      return (
        <HStack gap={1} wrap="wrap">
          {value.choices.map((choice) => (
            <Token key={choice} label={choice} />
          ))}
        </HStack>
      );
  }
}
