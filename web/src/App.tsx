import { AppShell } from '@astryxdesign/core/AppShell';
import { Banner } from '@astryxdesign/core/Banner';
import { Button } from '@astryxdesign/core/Button';
import { EmptyState } from '@astryxdesign/core/EmptyState';
import { LinkProvider } from '@astryxdesign/core/Link';
import { Theme } from '@astryxdesign/core/theme';
import { useToast } from '@astryxdesign/core/Toast';
import { TopNav, TopNavHeading } from '@astryxdesign/core/TopNav';
import { QueryClientProvider, useMutation, useQueryClient } from '@tanstack/react-query';
import { useState } from 'react';
import { createBrowserRouter, createHashRouter, Link, Outlet, ScrollRestoration } from 'react-router';
import { RouterProvider } from 'react-router/dom';
import { logOut } from './api/generated/client';
import { createQueryClient } from './api/query-client';
import { hasCode } from './api/request';
import { renewSession } from './api/session';
import { defaultThemeSlug, themes } from './astryx-themes';
import { SearchShortcut } from './items/SearchShortcut';
import { Logo } from './Logo';
import { LocationNav } from './locations/LocationNav';
import { ApiKeysPage } from './pages/ApiKeysPage';
import { EditFieldPage, NewFieldPage } from './pages/FieldFormPage';
import { FieldSettingsPage } from './pages/FieldSettingsPage';
import { EditItemPage, NewItemPage } from './pages/ItemFormPage';
import { ItemPage } from './pages/ItemPage';
import { ItemsPage } from './pages/ItemsPage';
import { ItemLabelPage, LabelsPage } from './pages/LabelsPage';
import { EditLocationPage, NewLocationPage } from './pages/LocationFormPage';
import { LocationPage } from './pages/LocationPage';
import { PageTitle } from './pages/PageTitle';
import { SignInSettingsPage } from './pages/SignInSettingsPage';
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

function ResetDemoButton() {
  const queryClient = useQueryClient();
  const showToast = useToast();
  const [isResetting, setIsResetting] = useState(false);

  async function handleReset() {
    setIsResetting(true);
    try {
      const { resetDemoStore } = await import('./demo/store');
      resetDemoStore();
      queryClient.removeQueries({ type: 'inactive' });
      await queryClient.resetQueries();
      showToast({ body: 'Demo data reset' });
    } finally {
      setIsResetting(false);
    }
  }

  return (
    <Button
      label="Reset demo"
      variant="ghost"
      isLoading={isResetting}
      onClick={() => void handleReset()}
    />
  );
}

function DemoBanner() {
  return (
    <Banner
      container="section"
      status="info"
      title="Demo mode"
      description="Changes stay in this tab and reset on reload."
    />
  );
}

function Frame() {
  return (
    <LinkProvider component={Link}>
      <Theme theme={themes[defaultThemeSlug]}>
        <SessionGate>
          <Outlet />
        </SessionGate>
        <ScrollRestoration />
      </Theme>
    </LinkProvider>
  );
}

function Layout() {
  return (
    <>
      {/* What is scrolled into view, as by the Tab key, stops below the top bar. */}
      <style>{'html { scroll-padding-top: var(--spacing-12); }'}</style>
      <AppShell
        // The page itself scrolls, which is what the router can restore.
        height="auto"
        contentPadding={0}
        banner={import.meta.env.VITE_DEMO === '1' ? <DemoBanner /> : undefined}
        sideNav={<LocationNav />}
        topNav={
          <TopNav
            heading={
              <TopNavHeading logo={<Logo size={24} />} heading="PrinceInventory" headingHref="/" />
            }
            endContent={
              <>
                <Button label="Settings" variant="ghost" href="/settings/fields" />
                {import.meta.env.VITE_DEMO === '1' ? <ResetDemoButton /> : <SignOutButton />}
              </>
            }
          />
        }
      >
        <Outlet />
        <SearchShortcut />
      </AppShell>
    </>
  );
}

// Labels are printed, so their pages have no app shell.
function PrintLayout() {
  return (
    <main>
      <Outlet />
    </main>
  );
}

function PageNotFound() {
  return (
    <>
      <PageTitle page="Page not found" />
      <EmptyState
        headingLevel={1}
        title="Page not found"
        description="The requested page does not exist."
      />
    </>
  );
}

const createRouter =
  import.meta.env.VITE_DEMO === '1' ? createHashRouter : createBrowserRouter;

const router = createRouter([
  {
    element: <Frame />,
    children: [
      {
        element: <Layout />,
        children: [
          { path: '/', element: <ItemsPage /> },
          { path: '/items/new', element: <NewItemPage /> },
          { path: '/items/:id', element: <ItemPage /> },
          { path: '/items/:id/edit', element: <EditItemPage /> },
          { path: '/locations/new', element: <NewLocationPage /> },
          { path: '/locations/:id', element: <LocationPage /> },
          { path: '/locations/:id/edit', element: <EditLocationPage /> },
          { path: '/settings/api-keys', element: <ApiKeysPage /> },
          { path: '/settings/fields', element: <FieldSettingsPage /> },
          { path: '/settings/sign-in', element: <SignInSettingsPage /> },
          ...(['item', 'location'] as const).flatMap((entityType) => [
            {
              path: `/settings/fields/${entityType}/new`,
              element: <NewFieldPage key={entityType} entityType={entityType} />,
            },
            {
              path: `/settings/fields/${entityType}/:key/edit`,
              element: <EditFieldPage key={entityType} entityType={entityType} />,
            },
          ]),
          { path: '*', element: <PageNotFound /> },
        ],
      },
      {
        element: <PrintLayout />,
        children: [
          { path: '/labels', element: <LabelsPage /> },
          { path: '/items/:id/label', element: <ItemLabelPage /> },
        ],
      },
    ],
  },
]);

export function App() {
  return (
    <QueryClientProvider client={queryClient}>
      <RouterProvider router={router} />
    </QueryClientProvider>
  );
}
