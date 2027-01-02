import { useMediaQuery } from '@astryxdesign/core/hooks';
import { InputGroup, InputGroupText } from '@astryxdesign/core/InputGroup';
import { Kbd } from '@astryxdesign/core/Kbd';
import { TextInput } from '@astryxdesign/core/TextInput';
import { useEffect, useLayoutEffect, useRef, useState, type Ref } from 'react';
import { MAX_SEARCH_LENGTH } from './item-filter';
import { searchSender } from './search-text';

interface SearchBoxProps {
  /** The search the list shows. */
  value: string;
  onSearch: (text: string) => void;
  ref: Ref<HTMLInputElement>;
}

/** A text box that searches as you type. */
export function SearchBox({ value, onSearch, ref }: SearchBoxProps) {
  // Browsers do not tell whether there is a keyboard; a mouse or trackpad suggests one.
  const hasFinePointer = useMediaQuery('(hover: hover) and (pointer: fine)');
  const [draft, setDraft] = useState(value);
  // A waiting search must reach the filters of the latest render, not of the keystroke's.
  const latest = useRef(onSearch);
  useLayoutEffect(() => {
    latest.current = onSearch;
  });
  const [sender] = useState(() => searchSender(value, (text) => latest.current(text)));
  useEffect(() => {
    if (sender.follow(value)) {
      setDraft(value);
    }
  }, [sender, value]);
  useEffect(() => sender.cancel, [sender]);

  return (
    <InputGroup label="Items" isLabelHidden>
      <TextInput
        ref={ref}
        label="Search"
        placeholder="Search items…"
        startIcon="search"
        hasClear
        enterKeyHint="search"
        value={draft}
        onChange={(typed) => {
          // The server counts characters, not UTF-16 units.
          const text = Array.from(typed).slice(0, MAX_SEARCH_LENGTH).join('');
          setDraft(text);
          sender.type(text);
        }}
        onEnter={() => sender.submit(draft)}
      />
      {hasFinePointer && (
        <InputGroupText>
          <Kbd keys="mod+k" />
        </InputGroupText>
      )}
    </InputGroup>
  );
}
