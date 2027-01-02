import { Card } from '@astryxdesign/core/Card';
import { CodeBlock } from '@astryxdesign/core/CodeBlock';
import { Grid } from '@astryxdesign/core/Grid';
import { HStack } from '@astryxdesign/core/HStack';
import { Link } from '@astryxdesign/core/Link';
import { StackItem } from '@astryxdesign/core/Stack';
import { Heading, Text } from '@astryxdesign/core/Text';
import { VStack } from '@astryxdesign/core/VStack';
import { CodeIcon, SparkIcon, TerminalIcon } from '../icons';
import { IconTile } from './IconTile';

const USES = [
  {
    topic: 'cli',
    icon: TerminalIcon,
    name: 'Command line',
    purpose: 'pinv: terminal, scripts and backups.',
    path: '',
    linkText: 'Set up pinv',
  },
  {
    topic: 'ai',
    icon: SparkIcon,
    name: 'AI apps',
    purpose: 'Let an assistant find or add things (MCP).',
    path: '/api/v1/mcp',
    linkText: 'Connect an AI app',
  },
  {
    topic: 'api',
    icon: CodeIcon,
    name: 'API',
    purpose: 'Your own programs and automations.',
    path: '/api/v1',
    linkText: 'Read the API guide',
  },
];

/** What an API key is for: each use with this server's address for it and its page of instructions. */
export function KeyUses() {
  const server = new URL(import.meta.env.BASE_URL, window.location.origin).href.replace(/\/$/, '');

  return (
    <VStack gap={3}>
      <Heading level={2}>Connect something</Heading>
      <Grid columns={{ minWidth: 240, max: 3 }} gap={3}>
        {USES.map((use) => (
          <UseCard key={use.topic} use={use} address={server + use.path} />
        ))}
      </Grid>
    </VStack>
  );
}

function UseCard({ use, address }: { use: (typeof USES)[number]; address: string }) {
  const { topic, icon, name, purpose, linkText } = use;

  return (
    <Card padding={4}>
      <VStack gap={3} height="100%">
        <HStack>
          <IconTile icon={icon} />
        </HStack>
        <StackItem size="fill">
          <VStack gap={1}>
            <Heading level={3}>{name}</Heading>
            <Text type="supporting">{purpose}</Text>
          </VStack>
        </StackItem>
        <CodeBlock code={address} isWrapped width="100%" size="sm" />
        <Link href={`https://princeworks.app/inventory/support/${topic}/`} isExternalLink>
          {linkText}
        </Link>
      </VStack>
    </Card>
  );
}
