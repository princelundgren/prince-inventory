import { useState } from 'react';
import type { FieldDefinition } from '../api/generated/model';
import { textOf, type FieldTexts } from './field-form';
import { FieldControl } from './FieldControl';

interface FieldControlsProps {
  definitions: FieldDefinition[];
  texts: FieldTexts;
  onChange: (key: string, text: string | string[]) => void;
  onRefusedDate: (key: string, isRefused: boolean) => void;
  /** What is wrong with a field, by key. */
  problems: ReadonlyMap<string, string> | undefined;
  /** Whether the server fills in the default of an empty field. */
  hasDefaults: boolean;
}

/** A control for every custom field. */
export function FieldControls({
  definitions,
  texts,
  onChange,
  onRefusedDate,
  problems,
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
        problem={problems?.get(key)}
        hasDefaults={hasDefaults}
      />
    );
  });
}

/** Keeps track of the date controls that hold a date they refuse. */
export function useRefusedDates() {
  const [keys, setKeys] = useState<ReadonlySet<string>>(new Set());
  const onRefusedDate = (key: string, isRefused: boolean) =>
    setKeys((keys) => {
      const others = [...keys].filter((other) => other !== key);
      return new Set(isRefused ? [...others, key] : others);
    });
  return { hasRefusedDate: keys.size > 0, onRefusedDate };
}
