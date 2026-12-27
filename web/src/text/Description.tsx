import { Link } from '@astryxdesign/core/Link';
import { Text } from '@astryxdesign/core/Text';
import { splitLinks } from './split-links';

/** A stored description as plain text, with the web addresses in it as links to new tabs. */
export function Description({ text }: { text: string }) {
  return (
    <Text style={{ whiteSpace: 'pre-line', overflowWrap: 'anywhere' }}>
      {splitLinks(text).map((part, index) =>
        part.isLink ? (
          <Link key={index} href={part.text} isExternalLink hasUnderline>
            {part.text}
          </Link>
        ) : (
          part.text
        ),
      )}
    </Text>
  );
}
