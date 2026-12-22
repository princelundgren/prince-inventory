import { AppShell } from '@astryxdesign/core/AppShell';
import { Badge } from '@astryxdesign/core/Badge';
import { Heading } from '@astryxdesign/core/Heading';
import { Text } from '@astryxdesign/core/Text';
import { Theme } from '@astryxdesign/core/theme';
import { TopNav, TopNavHeading } from '@astryxdesign/core/TopNav';
import { VStack } from '@astryxdesign/core/VStack';
import { QueryClient, QueryClientProvider, useQuery } from '@tanstack/react-query';
import { BrowserRouter, Route, Routes } from 'react-router';
import { defaultThemeSlug, themes } from './astryx-themes';

interface HealthStatus {
  status: string;
  version: string;
}

const queryClient = new QueryClient();

async function fetchHealth(signal: AbortSignal): Promise<HealthStatus> {
  const response = await fetch('/api/v1/health', { signal });
  if (!response.ok) {
    throw new Error(`Health check returned ${response.status}`);
  }
  return (await response.json()) as HealthStatus;
}

function HomePage() {
  const health = useQuery({
    queryKey: ['health'],
    queryFn: ({ signal }) => fetchHealth(signal),
    retry: false,
  });

  const statusLabel = health.isPending
    ? 'Checking server...'
    : health.isError
      ? 'Server unavailable'
      : `${health.data.status} (v${health.data.version})`;

  const statusVariant = health.isPending
    ? 'neutral'
    : health.isError
      ? 'warning'
      : 'success';

  return (
    <VStack gap={4} padding={6} maxWidth={720}>
      <Heading level={1}>Prince Inventory</Heading>
      <Text type="body" color="secondary">
        Self-hosted household inventory with typed custom fields and a CLI-first workflow.
      </Text>
      <VStack gap={2} hAlign="start">
        <Text type="label">API Status</Text>
        <Badge label={statusLabel} variant={statusVariant} />
      </VStack>
    </VStack>
  );
}

export function App() {
  return (
    <QueryClientProvider client={queryClient}>
      <BrowserRouter>
        <Theme theme={themes[defaultThemeSlug]}>
          <AppShell
            contentPadding={0}
            topNav={<TopNav heading={<TopNavHeading heading="Prince Inventory" headingHref="/" />} />}
          >
            <Routes>
              <Route path="/" element={<HomePage />} />
              <Route
                path="*"
                element={
                  <VStack gap={2} padding={6}>
                    <Heading level={2}>Page not found</Heading>
                    <Text type="body" color="secondary">
                      The requested page does not exist.
                    </Text>
                  </VStack>
                }
              />
            </Routes>
          </AppShell>
        </Theme>
      </BrowserRouter>
    </QueryClientProvider>
  );
}
