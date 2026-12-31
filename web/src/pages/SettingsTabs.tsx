import { Tab, TabList } from '@astryxdesign/core/TabList';

const PAGES = {
  fields: 'Custom fields',
  'api-keys': 'API keys',
  people: 'People',
  'sign-in': 'Sign-in',
};

/** Links between the pages of the settings. */
export function SettingsTabs({ page }: { page: keyof typeof PAGES }) {
  return (
    <TabList value={page} onChange={() => undefined} hasDivider>
      {Object.entries(PAGES).map(([value, label]) => (
        <Tab key={value} value={value} label={label} href={`/settings/${value}`} />
      ))}
    </TabList>
  );
}
