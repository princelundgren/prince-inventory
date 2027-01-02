import { listAddress, type ItemFilter } from './item-filter';

/** How long after the last keystroke the search is sent. */
export const SEARCH_DELAY_MS = 250;

/** The filter searching for `text`, from its first page. */
export function withQuery(filter: ItemFilter, text: string): ItemFilter {
  return { ...filter, q: text.trim() || undefined, offset: undefined };
}

/** Whether going from one filter to the other changes no more than the search and the page. */
export function isTextOnlyChange(from: ItemFilter, to: ItemFilter): boolean {
  const others = (filter: ItemFilter) =>
    listAddress({ ...filter, q: undefined, offset: undefined });
  return others(from) === others(to);
}

/**
 * Decides when the text typed in a search box is sent. `shown` is the search the list shows at
 * first; `send` gets a trimmed search that differs from it.
 */
export function searchSender(shown: string, send: (text: string) => void) {
  let timer: ReturnType<typeof setTimeout> | undefined;
  let current = shown;
  const cancel = () => clearTimeout(timer);
  const submit = (text: string) => {
    cancel();
    const search = text.trim();
    if (search !== current) {
      current = search;
      send(search);
    }
  };
  return {
    /** Sends after the typing stops, and a cleared box at once. */
    type(text: string) {
      cancel();
      if (text === '') {
        submit(text);
      } else {
        timer = setTimeout(() => submit(text), SEARCH_DELAY_MS);
      }
    },
    submit,
    cancel,
    /**
     * Takes note of the search the list now shows. `true` means it came from elsewhere: the box
     * shows it, and what waited to be sent is dropped.
     */
    follow(search: string): boolean {
      if (search === current) {
        return false;
      }
      cancel();
      current = search;
      return true;
    },
  };
}
