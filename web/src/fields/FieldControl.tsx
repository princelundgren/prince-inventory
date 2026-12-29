import type { ISODateString } from '@astryxdesign/core/Calendar';
import { DateInput } from '@astryxdesign/core/DateInput';
import { MultiSelector } from '@astryxdesign/core/MultiSelector';
import { Selector } from '@astryxdesign/core/Selector';
import { TextArea } from '@astryxdesign/core/TextArea';
import { TextInput } from '@astryxdesign/core/TextInput';
import { Typeahead, TypeaheadItem } from '@astryxdesign/core/Typeahead';
import { VStack } from '@astryxdesign/core/VStack';
import { useQueryClient } from '@tanstack/react-query';
import { useEffect, useMemo, useRef, useState } from 'react';
import type { EntityType, FieldDefinition } from '../api/generated/model';
import {
  committedFieldValue,
  fieldValueCountLabel,
  hasLineBreak,
  insertMultilinePaste,
  lazyFieldValueSource,
  MAX_FIELD_VALUE_SUGGESTIONS,
  selectedFieldValueOption,
} from './field-value-options';
import { fieldLabel, valueText } from './field-values';
import { fieldValuesQuery } from './fields-query';

const BOOLEAN_OPTIONS = [
  { value: 'true', label: 'Yes' },
  { value: 'false', label: 'No' },
];

interface FieldControlProps {
  definition: FieldDefinition;
  text: string | string[];
  onChange: (text: string | string[]) => void;
  /** Called with whether the control shows a typed date that it does not give to `onChange`. */
  onRefusedDate: (isRefused: boolean) => void;
  /** Called with whether a text typeahead holds typed text not yet committed to `onChange`. */
  onPendingText?: (hasPending: boolean) => void;
  problem: string | undefined;
  /** Whether the server fills in the default of a control left empty. */
  hasDefaults: boolean;
  /** Whether text fields suggest previously stored values from the server. Defaults to true. */
  hasSuggestions?: boolean;
}

/** The control for the type of a custom field. */
export function FieldControl(props: FieldControlProps) {
  const {
    definition,
    text,
    onChange,
    onRefusedDate,
    onPendingText,
    problem,
    hasDefaults,
    hasSuggestions = true,
  } = props;
  const { entity_type, key, field_type, choices, default_value } = definition;
  const [isMultiline, setIsMultiline] = useState(
    () => typeof text === 'string' && hasLineBreak(text),
  );
  const textAreaRef = useRef<HTMLTextAreaElement>(null);
  const pendingCaretRef = useRef<number | null>(null);
  if (!isMultiline && typeof text === 'string' && hasLineBreak(text)) {
    setIsMultiline(true);
  }
  useEffect(() => {
    if (!isMultiline || pendingCaretRef.current === null) {
      return;
    }
    const caret = pendingCaretRef.current;
    pendingCaretRef.current = null;
    const element = textAreaRef.current;
    if (element !== null) {
      element.focus();
      element.setSelectionRange(caret, caret);
    }
  }, [isMultiline]);
  const defaultText =
    hasDefaults && default_value !== null
      ? `Left empty, it gets ${valueText(default_value, definition)}.`
      : undefined;
  const shared = {
    label: fieldLabel(definition),
    description: defaultText,
    width: '100%',
    status: problem === undefined ? undefined : { type: 'error' as const, message: problem },
  };

  if (typeof text !== 'string') {
    return (
      <MultiSelector
        {...shared}
        options={choices}
        triggerDisplay="labels"
        hasClear
        value={text}
        onChange={onChange}
      />
    );
  }
  switch (field_type) {
    case 'text':
      if (!hasSuggestions || isMultiline) {
        return <TextArea {...shared} ref={textAreaRef} rows={2} value={text} onChange={onChange} />;
      }
      return (
        <TextFieldTypeahead
          {...shared}
          entityType={entity_type}
          fieldKey={key}
          text={text}
          onChange={onChange}
          onMultilineText={(next, caret) => {
            pendingCaretRef.current = caret;
            setIsMultiline(true);
            onChange(next);
          }}
          onPendingText={onPendingText}
        />
      );
    case 'integer':
    case 'float':
      return <TextInput {...shared} value={text} onChange={onChange} />;
    case 'url':
      return <TextInput {...shared} type="url" value={text} onChange={onChange} />;
    case 'date':
      return (
        <DateInput
          {...shared}
          // A browser's own date control does not report a half-typed date.
          presentation="adaptive-bottom-sheet"
          format="system_date"
          placeholder="YYYY-MM-DD"
          hasClear
          value={text === '' ? undefined : (text as ISODateString)}
          onChange={(date) => onChange(date ?? '')}
          onEntryErrorChange={(error) => onRefusedDate(error !== null)}
        />
      );
    case 'boolean':
    case 'choice': {
      const choiceOptions = choices.map((choice) => ({ value: choice, label: choice }));
      return (
        <Selector
          {...shared}
          options={field_type === 'boolean' ? BOOLEAN_OPTIONS : choiceOptions}
          hasClear
          value={text === '' ? null : text}
          onChange={(choice) => onChange(choice ?? '')}
        />
      );
    }
  }
}

interface TextFieldTypeaheadProps {
  entityType: EntityType;
  fieldKey: string;
  label: string;
  description: string | undefined;
  width: string;
  status: { type: 'error'; message: string } | undefined;
  text: string;
  onChange: (text: string) => void;
  onMultilineText: (text: string, caret: number) => void;
  onPendingText?: (hasPending: boolean) => void;
}

const FIELD_VALUES_STALE_MS = 30_000;

function TextFieldTypeahead({
  entityType,
  fieldKey,
  label,
  description,
  width,
  status,
  text,
  onChange,
  onMultilineText,
  onPendingText,
}: TextFieldTypeaheadProps) {
  const queryClient = useQueryClient();
  const source = useMemo(
    () =>
      lazyFieldValueSource(
        () =>
          queryClient.fetchQuery({
            ...fieldValuesQuery(entityType, fieldKey),
            staleTime: FIELD_VALUES_STALE_MS,
          }),
        MAX_FIELD_VALUE_SUGGESTIONS,
      ),
    [queryClient, entityType, fieldKey],
  );
  const selected = useMemo(() => selectedFieldValueOption(text), [text]);
  const typedRef = useRef('');
  const isOpenRef = useRef(false);
  const onPendingTextRef = useRef(onPendingText);
  onPendingTextRef.current = onPendingText;

  useEffect(() => () => onPendingTextRef.current?.(false), []);

  return (
    <VStack
      width={width}
      onPasteCapture={(event) => {
        const pasted = event.clipboardData.getData('text/plain');
        const target = event.target;
        const current = target instanceof HTMLInputElement ? target.value : text;
        const start =
          target instanceof HTMLInputElement
            ? (target.selectionStart ?? current.length)
            : current.length;
        const end =
          target instanceof HTMLInputElement
            ? (target.selectionEnd ?? current.length)
            : current.length;
        const next = insertMultilinePaste(current, pasted, start, end);
        if (next === undefined) {
          return;
        }
        event.preventDefault();
        typedRef.current = '';
        onPendingText?.(false);
        // Textarea values normalize CR/CRLF line endings to LF.
        const caret = start + pasted.replace(/\r\n?/g, '\n').length;
        onMultilineText(next, caret);
      }}
    >
      <Typeahead
        label={label}
        description={description}
        width="100%"
        status={status}
        placeholder="Type or pick a value"
        emptySearchText="Type a non-blank value"
        searchSource={source}
        value={selected}
        onChange={(picked) => {
          typedRef.current = '';
          onPendingText?.(false);
          const value = committedFieldValue(picked);
          if (hasLineBreak(value)) {
            onMultilineText(value, value.length);
          } else {
            onChange(value);
          }
        }}
        onChangeQuery={(query) => {
          typedRef.current = query;
          const trimmed = query.trim();
          onPendingText?.(trimmed !== '' && trimmed !== text);
        }}
        onOpenChange={(isOpen) => {
          isOpenRef.current = isOpen;
        }}
        onKeyDown={(event) => {
          if (event.key === 'Escape' && !isOpenRef.current) {
            typedRef.current = '';
            onPendingText?.(false);
          }
        }}
        onBlur={(event) => {
          const next = event.relatedTarget;
          if (
            next instanceof Element &&
            (next.closest('[role="listbox"], [role="option"]') !== null ||
              event.currentTarget.closest('.astryx-typeahead')?.contains(next))
          ) {
            return;
          }
          const trimmed = typedRef.current.trim();
          typedRef.current = '';
          onPendingText?.(false);
          if (trimmed !== '' && trimmed !== text) {
            onChange(trimmed);
          }
        }}
        renderItem={(item) => (
          <TypeaheadItem
            item={item}
            description={
              item.auxiliaryData?.count === undefined
                ? undefined
                : fieldValueCountLabel(item.auxiliaryData.count, entityType)
            }
          />
        )}
        hasEntriesOnFocus
        hasClear
        maxMenuItems={MAX_FIELD_VALUE_SUGGESTIONS}
        debounceMs={0}
      />
    </VStack>
  );
}
