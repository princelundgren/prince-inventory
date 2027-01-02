import { Card } from '@astryxdesign/core/Card';
import { EmptyState } from '@astryxdesign/core/EmptyState';
import { HStack } from '@astryxdesign/core/HStack';
import { Icon } from '@astryxdesign/core/Icon';
import { StackItem } from '@astryxdesign/core/Stack';
import { Text } from '@astryxdesign/core/Text';
import { useQuery } from '@tanstack/react-query';
import { KeyIcon } from '../icons';
import { KeyList } from '../keys/KeyList';
import { apiKeysQuery } from '../keys/keys-query';
import { KeyUses } from '../keys/KeyUses';
import { NewKeyButton } from '../keys/NewKeyButton';
import { NotLoaded } from './missing-data';
import { RecordPage } from './RecordPage';
import { SettingsTabs } from './SettingsTabs';

export function ApiKeysPage() {
  const keys = useQuery(apiKeysQuery);

  if (keys.data === undefined) {
    return <NotLoaded title="Could not get the API keys" queries={[keys]} />;
  }
  return (
    <RecordPage title="API keys">
      <SettingsTabs page="api-keys" />
      <HStack gap={3} vAlign="center">
        <StackItem size="fill">
          <Text color="secondary">Keys let other programs use your inventory.</Text>
        </StackItem>
        <StackItem>
          <NewKeyButton />
        </StackItem>
      </HStack>
      <Card padding={1}>
        {keys.data.length === 0 ? (
          <EmptyState
            isCompact
            icon={<Icon icon={KeyIcon} size="lg" color="secondary" />}
            title="No keys yet"
            description="Create one, then connect something to it."
          />
        ) : (
          <KeyList keys={keys.data} />
        )}
      </Card>
      <KeyUses />
    </RecordPage>
  );
}
