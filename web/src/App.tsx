import { AppShell } from '@astryxdesign/core/AppShell';
import { EmptyState } from '@astryxdesign/core/EmptyState';
import { LinkProvider } from '@astryxdesign/core/Link';
import { Theme } from '@astryxdesign/core/theme';
import { TopNav, TopNavHeading } from '@astryxdesign/core/TopNav';
import { QueryClientProvider } from '@tanstack/react-query';
import type { ReactNode } from 'react';
import { createBrowserRouter, createHashRouter, Link, Navigate, Outlet, ScrollRestoration, useMatches } from 'react-router';
import { RouterProvider } from 'react-router/dom';
import { createQueryClient } from './api/query-client';
import { defaultThemeSlug, themes } from './astryx-themes';
import { DemoBanner } from './demo/DemoBanner';
import { SearchShortcut } from './items/SearchShortcut';
import { Logo } from './Logo';
import { LocationNav } from './locations/LocationNav';
import { AccountPage } from './pages/AccountPage';
import { ApiKeysPage } from './pages/ApiKeysPage';
import { EditFieldPage, NewFieldPage } from './pages/FieldFormPage';
import { FieldSettingsPage } from './pages/FieldSettingsPage';
import { EditItemPage, NewItemPage } from './pages/ItemFormPage';
import { ItemPage } from './pages/ItemPage';
import { ItemsPage } from './pages/ItemsPage';
import { JoinPage } from './pages/JoinPage';
import { ItemLabelPage, LabelsPage } from './pages/LabelsPage';
import { EditLocationPage, NewLocationPage } from './pages/LocationFormPage';
import { LocationPage } from './pages/LocationPage';
import { PageTitle } from './pages/PageTitle';
import { PeopleSettingsPage } from './pages/PeopleSettingsPage';
import { SessionGate } from './SessionGate';
import { TopBarActions } from './TopBarActions';

const queryClient = createQueryClient();

function Themed({ children }: { children: ReactNode }) {
  return (
    <LinkProvider component={Link}>
      <Theme theme={themes[defaultThemeSlug]}>
        {children}
        <ScrollRestoration />
      </Theme>
    </LinkProvider>
  );
}

function Frame() {
  return (
    <Themed>
      <SessionGate>
        <Outlet />
      </SessionGate>
    </Themed>
  );
}

/** The route handle of a record's page, whose cards stand on the page's background. */
const RECORD_PAGE = 'record';

function Layout() {
  const isRecordPage = useMatches().some((match) => match.handle === RECORD_PAGE);
  return (
    <>
      {/* What is scrolled into view, as by the Tab key, stops below the top bar. */}
      <style>{'html { scroll-padding-top: var(--spacing-12); }'}</style>
      <AppShell
        // The page itself scrolls, which is what the router can restore.
        height="auto"
        contentPadding={0}
        variant={isRecordPage ? 'wash' : 'elevated'}
        banner={import.meta.env.VITE_DEMO === '1' ? <DemoBanner /> : undefined}
        sideNav={<LocationNav />}
        topNav={
          <TopNav
            heading={
              <TopNavHeading logo={<Logo size={24} />} heading="PrinceInventory" headingHref="/" />
            }
            endContent={<TopBarActions />}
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
  // Outside the frame, whose gate would show the sign-in page to whoever has no session yet.
  {
    path: '/join',
    element: (
      <Themed>
        <JoinPage />
      </Themed>
    ),
  },
  {
    element: <Frame />,
    children: [
      {
        element: <Layout />,
        children: [
          { path: '/', element: <ItemsPage /> },
          { path: '/account', element: <AccountPage /> },
          { path: '/items/new', element: <NewItemPage /> },
          { path: '/items/:id', element: <ItemPage />, handle: RECORD_PAGE },
          { path: '/items/:id/edit', element: <EditItemPage /> },
          { path: '/locations/new', element: <NewLocationPage /> },
          { path: '/locations/:id', element: <LocationPage />, handle: RECORD_PAGE },
          { path: '/locations/:id/edit', element: <EditLocationPage /> },
          { path: '/settings/api-keys', element: <ApiKeysPage /> },
          { path: '/settings/fields', element: <FieldSettingsPage /> },
          { path: '/settings/people', element: <PeopleSettingsPage /> },
          // Where the account page was before.
          { path: '/settings/sign-in', element: <Navigate to="/account" replace /> },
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
