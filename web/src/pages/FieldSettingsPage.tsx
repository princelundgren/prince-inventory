import { Button } from '@astryxdesign/core/Button';
import { HStack } from '@astryxdesign/core/HStack';
import { Heading, Text } from '@astryxdesign/core/Text';
import { VStack } from '@astryxdesign/core/VStack';
import { useQuery } from '@tanstack/react-query';
import type { ReactNode } from 'react';
import type { EntityType, FieldDefinition } from '../api/generated/model';
import { FieldList } from '../fields/FieldList';
import { itemFieldsQuery, locationFieldsQuery } from '../fields/fields-query';
import { PresetMenu } from '../fields/PresetMenu';
import { NotLoaded } from './missing-data';
import { RecordPage } from './RecordPage';
import { SettingsTabs } from './SettingsTabs';

export function FieldSettingsPage() {
  const items = useQuery(itemFieldsQuery);
  const locations = useQuery(locationFieldsQuery);

  if (items.data === undefined || locations.data === undefined) {
    return <NotLoaded title="Could not get the custom fields" queries={[items, locations]} />;
  }
  return (
    <RecordPage title="Custom fields">
      <SettingsTabs page="fields" />
      <FieldSection
        title="Item fields"
        entityType="item"
        fields={items.data}
        actions={<PresetMenu />}
      />
      <FieldSection title="Location fields" entityType="location" fields={locations.data} />
    </RecordPage>
  );
}

interface FieldSectionProps {
  title: string;
  entityType: EntityType;
  fields: FieldDefinition[];
  actions?: ReactNode;
}

function FieldSection({ title, entityType, fields, actions }: FieldSectionProps) {
  return (
    <VStack as="section" gap={2} aria-label={title}>
      <HStack gap={3} vAlign="center" hAlign="between" wrap="wrap">
        <Heading level={2}>{title}</Heading>
        <HStack gap={2} wrap="wrap">
          {actions}
          <Button label={`New ${entityType} field`} href={`/settings/fields/${entityType}/new`} />
        </HStack>
      </HStack>
      {fields.length === 0 ? (
        <Text color="secondary">No fields yet</Text>
      ) : (
        <FieldList entityType={entityType} fields={fields} />
      )}
    </VStack>
  );
}
