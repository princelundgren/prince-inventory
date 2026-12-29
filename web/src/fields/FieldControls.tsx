import { useState } from 'react';
import type { FieldDefinition } from '../api/generated/model';
import { textOf, type FieldTexts } from './field-form';
import { FieldControl } from './FieldControl';

interface FieldControlsProps {
  definitions: FieldDefinition[];
  texts: FieldTexts;
  onChange: (key: string, text: string | string[]) => void;
  onRefusedDate: (key: string, isRefused: boolean) => void;
  onPendingText?: (key: string, hasPending: boolean) => void;
  /** What is wrong with a field, if anything. */
  problemOf: (key: string) => string | undefined;
  /** Whether the server fills in the default of an empty field. */
  hasDefaults: boolean;
}

/** A control for every custom field. */
export function FieldControls({
  definitions,
  texts,
  onChange,
  onRefusedDate,
  onPendingText,
  problemOf,
  hasDefaults,
}: FieldControlsProps) {
  return definitions.map((definition) => {
    const { key } = definition;
    return (
      <FieldControl
        key={key}
        definition={definition}
        text={textOf(texts, key)}
        onChange={(text) => onChange(key, text)}
        onRefusedDate={(isRefused) => onRefusedDate(key, isRefused)}
        onPendingText={
          onPendingText === undefined
            ? undefined
            : (hasPending) => onPendingText(key, hasPending)
        }
        problem={problemOf(key)}
        hasDefaults={hasDefaults}
      />
    );
  });
}

function useKeyFlags() {
  const [keys, setKeys] = useState<ReadonlySet<string>>(new Set());
  const setFlag = (key: string, isSet: boolean) =>
    setKeys((keys) => {
      if (isSet === keys.has(key)) {
        return keys;
      }
      const others = [...keys].filter((other) => other !== key);
      return new Set(isSet ? [...others, key] : others);
    });
  return { hasAny: keys.size > 0, setFlag };
}

/** Keeps track of the date controls that hold a date they refuse. */
export function useRefusedDates() {
  const { hasAny: hasRefusedDate, setFlag: onRefusedDate } = useKeyFlags();
  return { hasRefusedDate, onRefusedDate };
}

/** Keeps track of text typeahead controls with typed text not yet committed to the form. */
export function usePendingTexts() {
  const { hasAny: hasPendingText, setFlag: onPendingText } = useKeyFlags();
  return { hasPendingText, onPendingText };
}
