import { AppShell } from '@astryxdesign/core/AppShell';
import { Button } from '@astryxdesign/core/Button';
import { EmptyState } from '@astryxdesign/core/EmptyState';
import { LinkProvider } from '@astryxdesign/core/Link';
import { Theme } from '@astryxdesign/core/theme';
import { useToast } from '@astryxdesign/core/Toast';
import { TopNav, TopNavHeading } from '@astryxdesign/core/TopNav';
import { QueryClientProvider, useMutation, useQueryClient } from '@tanstack/react-query';
import { createBrowserRouter, Link, Outlet, ScrollRestoration } from 'react-router';
import { RouterProvider } from 'react-router/dom';
import { logOut } from './api/generated/client';
import { createQueryClient } from './api/query-client';
import { hasCode } from './api/request';
import { renewSession } from './api/session';
import { defaultThemeSlug, themes } from './astryx-themes';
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
        sideNav={<LocationNav />}
        topNav={
          <TopNav
            heading={
              <TopNavHeading logo={<Logo size={24} />} heading="PrinceInventory" headingHref="/" />
            }
            endContent={
              <>
                <Button label="Settings" variant="ghost" href="/settings/fields" />
                <SignOutButton />
              </>
            }
          />
        }
      >
        <Outlet />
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
    <EmptyState
      headingLevel={1}
      title="Page not found"
      description="The requested page does not exist."
    />
  );
}

const router = createBrowserRouter([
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
