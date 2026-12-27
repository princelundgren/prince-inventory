export interface TextPart {
  text: string;
  isLink: boolean;
}

/** Ends at a space, a quote, a backtick, an angle bracket, or a character that cannot be seen. */
const ADDRESS = /\bhttps?:\/\/[^\s<>"`\p{Cc}\p{Cf}]+/giu;
const PUNCTUATION = new Set(['.', ',', ':', ';', '!', '?', "'", '”', '’', '»']);
const OPENING: Record<string, string> = { ')': '(', ']': '[', '}': '{' };

/** The text in parts, of which the links are the `http` and `https` addresses in it. */
export function splitLinks(text: string): TextPart[] {
  const parts: TextPart[] = [];
  let end = 0;
  for (const match of text.matchAll(ADDRESS)) {
    const address = withoutTrailing(match[0]);
    if (URL.canParse(address)) {
      parts.push({ text: text.slice(end, match.index), isLink: false });
      parts.push({ text: address, isLink: true });
      end = match.index + address.length;
    }
  }
  parts.push({ text: text.slice(end), isLink: false });
  return parts.filter((part) => part.text !== '');
}

/** Drops the punctuation of the sentence around an address, but not a bracket the address opened. */
function withoutTrailing(address: string): string {
  // How many more of each closing bracket there are than of its opening one.
  const unopened = new Map(
    Object.entries(OPENING).map(([closing, opening]) => [
      closing,
      address.split(closing).length - address.split(opening).length,
    ]),
  );
  let end = address.length;
  for (; end > 0; end -= 1) {
    const last = address.charAt(end - 1);
    const extra = unopened.get(last) ?? 0;
    if (extra > 0) {
      unopened.set(last, extra - 1);
    } else if (!PUNCTUATION.has(last)) {
      break;
    }
  }
  return address.slice(0, end);
}
