import { Text } from '@astryxdesign/core/Text';
import { useQuery } from '@tanstack/react-query';
import { KeyList } from '../keys/KeyList';
import { apiKeysQuery } from '../keys/keys-query';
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
      <Text color="secondary">pinv and other programs sign in with a key.</Text>
      {keys.data.length === 0 ? (
        <Text color="secondary">No keys yet</Text>
      ) : (
        <KeyList keys={keys.data} />
      )}
    </RecordPage>
  );
}
