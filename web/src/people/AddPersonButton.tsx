import { TextInput } from '@astryxdesign/core/TextInput';
import { useState } from 'react';
import { addPerson } from '../api/generated/client';
import { readRefusal } from '../api/refusal';
import { ConfirmedButton } from './ConfirmedButton';

/** Adds a person and shows the link they join by. */
export function AddPersonButton({ isDisabled }: { isDisabled: boolean }) {
  const [name, setName] = useState('');

  return (
    <ConfirmedButton
      button={{ label: 'Add person', variant: 'primary', isDisabled }}
      title="Add a person"
      subtitle="They get a link, by which they choose their password."
      submitLabel="Add"
      submitVariant="primary"
      isFilled={name.trim() !== ''}
      send={(confirmation) => addPerson({ name, ...confirmation })}
      ifUnconfirmed="If the list has them, make a new link for them, since this one cannot be shown."
      onClose={() => setName('')}
      fields={(error, clearError) => {
        const refusal = error === null ? undefined : readRefusal(error);
        return (
          <TextInput
            label="Name"
            isRequired
            hasAutoFocus
            autoComplete="off"
            width="100%"
            value={name}
            onChange={(value) => {
              setName(value);
              clearError();
            }}
            status={
              refusal?.field === 'name'
                ? { type: 'error', message: `The name ${refusal.problem}.` }
                : undefined
            }
          />
        );
      }}
    />
  );
}
