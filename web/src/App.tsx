import { AppShell } from '@astryxdesign/core/AppShell';
import { Button } from '@astryxdesign/core/Button';
import { EmptyState } from '@astryxdesign/core/EmptyState';
import { LinkProvider } from '@astryxdesign/core/Link';
import { Theme } from '@astryxdesign/core/theme';
import { useToast } from '@astryxdesign/core/Toast';
import { TopNav, TopNavHeading } from '@astryxdesign/core/TopNav';
import { QueryClientProvider, useMutation, useQueryClient } from '@tanstack/react-query';
import { BrowserRouter, Link, Route, Routes } from 'react-router';
import { logOut } from './api/generated/client';
import { createQueryClient } from './api/query-client';
import { hasCode } from './api/request';
import { renewSession } from './api/session';
import { defaultThemeSlug, themes } from './astryx-themes';
import { LocationNav } from './locations/LocationNav';
import { ItemPage } from './pages/ItemPage';
import { ItemsPage } from './pages/ItemsPage';
import { SessionGate } from './SessionGate';

const queryClient = createQueryClient();

function SignOutButton() {
  const queryClient = useQueryClient();
  const showToast = useToast();
  const signOut = useMutation({
    mutationFn: () => logOut(),
    onSuccess: () => renewSession(queryClient),
    onError: (error) => {
      if (!hasCode(error, 'unauthenticated')) {
        showToast({ type: 'error', body: `Not signed out: ${error.message}` });
      }
    },
  });
  return (
    <Button
      label="Sign out"
      variant="ghost"
      isLoading={signOut.isPending}
      onClick={() => signOut.mutate()}
    />
  );
}

export function App() {
  return (
    <QueryClientProvider client={queryClient}>
      <BrowserRouter>
        <LinkProvider component={Link}>
          <Theme theme={themes[defaultThemeSlug]}>
            <SessionGate>
              <AppShell
                contentPadding={0}
                sideNav={<LocationNav />}
                topNav={
                  <TopNav
                    heading={<TopNavHeading heading="Prince Inventory" headingHref="/" />}
                    endContent={<SignOutButton />}
                  />
                }
              >
                <Routes>
                  <Route path="/" element={<ItemsPage />} />
                  <Route path="/items/:id" element={<ItemPage />} />
                  <Route
                    path="*"
                    element={
                      <EmptyState
                        headingLevel={1}
                        title="Page not found"
                        description="The requested page does not exist."
                      />
                    }
                  />
                </Routes>
              </AppShell>
            </SessionGate>
          </Theme>
        </LinkProvider>
      </BrowserRouter>
    </QueryClientProvider>
  );
}
