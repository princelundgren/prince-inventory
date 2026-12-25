import type { ISODateString } from '@astryxdesign/core/Calendar';
import { DateInput } from '@astryxdesign/core/DateInput';
import { MultiSelector } from '@astryxdesign/core/MultiSelector';
import { Selector } from '@astryxdesign/core/Selector';
import { TextArea } from '@astryxdesign/core/TextArea';
import { TextInput } from '@astryxdesign/core/TextInput';
import type { FieldDefinition } from '../api/generated/model';
import { valueText } from '../items/field-values';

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
  problem: string | undefined;
  /** Whether the server fills in the default of a control left empty. */
  hasDefaults: boolean;
}

/** The control for the type of a custom field. */
export function FieldControl(props: FieldControlProps) {
  const { definition, text, onChange, onRefusedDate, problem, hasDefaults } = props;
  const { name, unit, field_type, choices, default_value } = definition;
  const defaultText =
    hasDefaults && default_value !== null
      ? `Left empty, it gets ${valueText(default_value, definition)}.`
      : undefined;
  const shared = {
    label: unit === null ? name : `${name} (${unit})`,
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
      return <TextArea {...shared} rows={2} value={text} onChange={onChange} />;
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
