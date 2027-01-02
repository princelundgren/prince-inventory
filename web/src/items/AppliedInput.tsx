import { TextInput } from '@astryxdesign/core/TextInput';
import { useState } from 'react';

interface AppliedInputProps {
  label: string;
  /** What the filter holds now. */
  applied: string | undefined;
  inputMode?: 'text' | 'decimal' | 'numeric';
  /** The text as the filter holds it, or `null` for text it cannot hold. */
  read: (text: string) => string | null;
  refusal: string;
  onCommit: (applied: string | undefined) => void;
}

/**
 * A text input that applies on Enter or on leaving it. Text rather than a number input, which would
 * change or drop what was typed.
 */
export function AppliedInput({
  label,
  applied,
  inputMode,
  read,
  refusal,
  onCommit,
}: AppliedInputProps) {
  const [draft, setDraft] = useState(applied ?? '');
  const [shown, setShown] = useState(applied);
  const [isRefused, setIsRefused] = useState(false);
  if (shown !== applied) {
    setShown(applied);
    setDraft(applied ?? '');
    setIsRefused(false);
  }
  const commit = () => {
    const text = draft.trim() === '' ? '' : read(draft.trim());
    if (text === null) {
      setIsRefused(true);
      return;
    }
    setDraft(text);
    setIsRefused(false);
    onCommit(text === '' ? undefined : text);
  };

  return (
    <TextInput
      size="sm"
      width="100%"
      label={label}
      inputMode={inputMode}
      value={draft}
      onChange={(value) => {
        setDraft(value);
        setIsRefused(false);
      }}
      onEnter={commit}
      onBlur={commit}
      status={isRefused ? { type: 'error', message: refusal } : undefined}
    />
  );
}
