import { CheckboxInput } from '@astryxdesign/core/CheckboxInput';
import { Selector } from '@astryxdesign/core/Selector';
import { TextArea } from '@astryxdesign/core/TextArea';
import { TextInput } from '@astryxdesign/core/TextInput';
import { useQuery } from '@tanstack/react-query';
import { useState } from 'react';
import { useParams } from 'react-router';
import { createField, listFields, updateField } from '../api/generated/client';
import type { EntityType, FieldDefinition, FieldType } from '../api/generated/model';
import {
  canEdit,
  defaultField,
  defaultText,
  definitionForm,
  EMPTY_DEFINITION,
  hasUnit,
  readDefinition,
  suggestedKey,
  type DefinitionForm,
} from '../fields/field-draft';
import { TODAY } from '../fields/field-form';
import { FieldControl } from '../fields/FieldControl';
import { itemFieldsQuery, locationFieldsQuery } from '../fields/fields-query';
import { TYPE_NAMES } from '../fields/type-names';
import { isCurrent, useFirst } from './form-data';
import { errorStatus } from './error-status';
import { FormPage } from './FormPage';
import { FieldNotEditable, FieldNotFound, NotLoaded } from './missing-data';

const SETTINGS = '/settings/fields';
const TYPE_OPTIONS = Object.entries(TYPE_NAMES).map(([value, label]) => ({ value, label }));

export function NewFieldPage({ entityType }: { entityType: EntityType }) {
  return <DefinitionFields entityType={entityType} />;
}

export function EditFieldPage({ entityType }: { entityType: EntityType }) {
  const { key = '' } = useParams();
  return <StoredFieldForm key={key} entityType={entityType} fieldKey={key} />;
}

function StoredFieldForm({ entityType, fieldKey }: { entityType: EntityType; fieldKey: string }) {
  const query = useQuery(entityType === 'item' ? itemFieldsQuery : locationFieldsQuery);
  const fields = useFirst(isCurrent(query) ? query.data : undefined);

  if (fields === undefined) {
    return <NotLoaded title="Could not get the field" queries={[query]} />;
  }
  const field = fields.find(({ key }) => key === fieldKey);
  if (field === undefined) {
    return <FieldNotFound />;
  }
  return canEdit(field) ? (
    <DefinitionFields entityType={entityType} field={field} />
  ) : (
    <FieldNotEditable />
  );
}

interface DefinitionFieldsProps {
  entityType: EntityType;
  /** The field to change, or nothing for a new one. */
  field?: FieldDefinition;
}

function DefinitionFields({ entityType, field }: DefinitionFieldsProps) {
  const [opened] = useState(field === undefined ? EMPTY_DEFINITION : definitionForm(field));
  const [form, setForm] = useState(opened);
  const [typedKey, setTypedKey] = useState<string>();
  const [isDateRefused, setIsDateRefused] = useState(false);
  const [isChecked, setIsChecked] = useState(false);
  const change = (changed: Partial<DefinitionForm>) => setForm((form) => ({ ...form, ...changed }));
  const key = field?.key ?? typedKey ?? suggestedKey(form.name);
  const { draft, problem } = readDefinition(form);
  const defaultValue = defaultField(form, `Default for new ${entityType}s`);
  const storedDate =
    field?.field_type === 'date' &&
    typeof field.default_value === 'string' &&
    field.default_value !== TODAY
      ? field.default_value
      : null;
  const isToday = form.type === 'date' && form.defaultText === TODAY;

  return (
    <FormPage
      title={field === undefined ? `New ${entityType} field` : `Edit ${field.name}`}
      hasChanges={
        JSON.stringify(form) !== JSON.stringify(opened) ||
        (typedKey ?? '') !== '' ||
        isDateRefused
      }
      check={() => {
        setIsChecked(true);
        return key !== '' && problem === undefined && !isDateRefused;
      }}
      save={async () => {
        // Read now, since the fields may have been moved while the form was open.
        const fields = await listFields(entityType);
        if (field === undefined) {
          await createField(entityType, key, { ...draft, sort_order: placeAfter(fields) });
        } else {
          const stored = fields.find((stored) => stored.key === key) ?? field;
          await updateField(entityType, key, { ...draft, sort_order: stored.sort_order });
        }
        return SETTINGS;
      }}
      cancelHref={SETTINGS}
      labels={{
        name: 'Name',
        key: 'Key',
        unit: 'Unit',
        choices: 'Choices',
        default: defaultValue.name,
      }}
    >
      {(problemOf) => (
        <>
          <TextInput
            label="Name"
            isRequired
            hasAutoFocus={field === undefined}
            width="100%"
            value={form.name}
            onChange={(name) => change({ name })}
            status={errorStatus(problemOf('name'))}
          />
          {field === undefined && (
            <TextInput
              label="Key"
              isRequired
              description="Names the field in the API and in pinv. It cannot be changed later."
              width="100%"
              value={key}
              onChange={setTypedKey}
              status={errorStatus(isChecked && key === '' ? 'Type a key.' : problemOf('key'))}
            />
          )}
          <Selector
            label="Type"
            width="100%"
            options={TYPE_OPTIONS}
            value={form.type}
            onChange={(type) => {
              if (type !== form.type) {
                setIsDateRefused(false);
                change({ type: type as FieldType, defaultText: '' });
              }
            }}
          />
          {hasUnit(form.type) && (
            <TextInput
              label="Unit"
              description="Such as kg or V."
              width="100%"
              value={form.unit}
              onChange={(unit) => change({ unit })}
              status={errorStatus(problemOf('unit'))}
            />
          )}
          {form.type === 'choice' && (
            <>
              <TextArea
                label="Choices"
                isRequired
                description="One on each line."
                width="100%"
                value={form.choices}
                onChange={(choices) => change({ choices })}
                status={errorStatus(problemOf('choices'))}
              />
              <CheckboxInput
                label="Several can be chosen"
                value={form.isMulti}
                onChange={(isMulti) => change({ isMulti })}
              />
            </>
          )}
          {form.type === 'date' && (
            <CheckboxInput
              label="Fill in today’s date"
              description={`In new ${entityType}s.`}
              value={isToday}
              onChange={(isChecked) => {
                setIsDateRefused(false);
                change({ defaultText: isChecked ? TODAY : (storedDate ?? '') });
              }}
            />
          )}
          {(form.type !== 'date' || (storedDate !== null && !isToday)) && (
            <FieldControl
              key={form.type}
              definition={defaultValue}
              text={defaultText(form, defaultValue)}
              onChange={(defaultText) => change({ defaultText })}
              onRefusedDate={setIsDateRefused}
              problem={(isChecked ? problem : undefined) ?? problemOf('default')}
              hasDefaults={false}
              hasSuggestions={false}
            />
          )}
        </>
      )}
    </FormPage>
  );
}

function placeAfter(fields: FieldDefinition[]): number {
  const last = Math.max(-1, ...fields.map(({ sort_order }) => sort_order));
  return Math.min(last + 1, Number.MAX_SAFE_INTEGER);
}
