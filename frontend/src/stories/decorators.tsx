import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import type { CkdStatus } from '../api/ckd';
import type { Scope } from '../api/authTypes';
import type { Decorator } from '@storybook/react-vite';
import { useState } from 'react';
import { MemoryRouter, Route, Routes } from 'react-router-dom';
import { SelectedPetProvider } from '../context/SelectedPetContext';
import { DisplaySettingsProvider } from '../context/DisplaySettingsProvider';
import { localToday, shiftDate } from '../lib/dates';
import {
  mockApiTokens,
  mockInstanceApiTokens,
  mockAppInfo,
  mockBestFluidDay,
  mockCkdStatus,
  mockCreatedToken,
  mockDaySummary,
  mockDisplaySettings,
  mockEliminationRecords,
  mockEliminationRangeSummary,
  mockEliminationRangeSummaryPooOnly,
  mockEliminationRangeSummaryWeeOnly,
  mockEliminationClassifierStatus,
  mockEliminationDaySummary,
  mockEmptyDaySummary,
  mockEmptyRangeSummary,
  mockNotifications,
  mockNutritionCalendarSettings,
  mockCumulativeFluidChartSettings,
  mockDeveloperModeSettings,
  mockNutritionRecords,
  mockNutritionSchedules,
  mockOidcConfigured,
  mockOidcEmpty,
  mockPetId,
  mockPets,
  mockRangeSummary,
  mockTelegramConfigured,
  mockTelegramEmpty,
  mockWeightRecords,
  mockWeightSummaryDaily,
  mockWeightSummaryDenseDaily,
  mockWeightSummaryDenseWeekly,
  mockWeightSummaryMonthly,
  mockWeightSummaryWeekly,
  mockHealthStateRecords,
  mockDailyMedAssignments,
  mockMedAssignments,
  mockMedBundles,
} from './fixtures';
import { tagsForWeightNote } from '../lib/weightNote';

/** Single router wrapper — use `parameters.route` per story to set the active path. */
export const withMemoryRouter: Decorator = (Story, { parameters }) => (
  <MemoryRouter initialEntries={[typeof parameters.route === 'string' ? parameters.route : '/']}>
    <Story />
  </MemoryRouter>
);

function seedUserSettings(client: QueryClient) {
  client.setQueryData(['user-settings', 'display'], mockDisplaySettings);
  client.setQueryData(['user-settings', 'nutrition_calendar'], mockNutritionCalendarSettings);
  client.setQueryData(['user-settings', 'cumulative_fluid_chart'], mockCumulativeFluidChartSettings);
  client.setQueryData(['user-settings', 'developer_mode'], mockDeveloperModeSettings);
}

function layoutDataDecorator(appInfo: typeof mockAppInfo): Decorator {
  return function LayoutDataDecorator(Story) {
    const client = makeMockClient();
    client.setQueryData(['pets'], mockPets);
    client.setQueryData(['me'], { subject: 'dev', email: null, name: 'Dev', display_name: 'Dev', kind: 'dev', scopes: [], roles: ['instance_admin'] });
    client.setQueryData(['app-info'], appInfo);
    seedUserSettings(client);
    client.setQueryData(['notifications-unread-count'], { count: 1 });
    client.setQueryData(['notifications'], mockNotifications);
    return (
      <QueryClientProvider client={client}>
        <DisplaySettingsProvider>
          <Story />
        </DisplaySettingsProvider>
      </QueryClientProvider>
    );
  };
}

/** Seeds the minimum query data needed for Layout (me, pets, app-info, display settings). */
export const withLayoutData: Decorator = layoutDataDecorator(mockAppInfo);

/** Same, with `DEMO_MODE` on, so the demo banner renders. */
export const withDemoLayoutData: Decorator = layoutDataDecorator({ ...mockAppInfo, demo_mode: true });

export function withSelectedPet(petId = mockPetId): Decorator {
  return function SelectedPetDecorator(Story) {
    const client = makeMockClient();
    client.setQueryData(['pets'], mockPets);
    client.setQueryData(['me'], { subject: 'dev', email: null, name: 'Dev', display_name: 'Dev', kind: 'dev', scopes: [], roles: ['instance_admin'] });
    client.setQueryData(['app-info'], mockAppInfo);

    return (
      <QueryClientProvider client={client}>
        <SelectedPetProvider initialPetId={petId}>
          <Story />
        </SelectedPetProvider>
      </QueryClientProvider>
    );
  };
}

const noopQueryFn = () => Promise.resolve(undefined);

function makeMockClient() {
  const client = new QueryClient({
    defaultOptions: {
      queries: {
        retry: false,
        staleTime: Infinity,
        refetchOnMount: false,
        refetchOnWindowFocus: false,
        // Catch-all: any query not pre-seeded returns undefined instead of hitting the network
        queryFn: noopQueryFn,
      },
    },
  });
  seedUserSettings(client);
  return client;
}

export function withNutritionDayPanel(date: string, petId: string, empty = false): Decorator {
  return function NutritionDayDecorator(Story) {
    const client = makeMockClient();
    client.setQueryData(['pets'], mockPets);
    client.setQueryData(['me'], { subject: 'dev', email: null, name: 'Dev', display_name: 'Dev', kind: 'dev', scopes: [], roles: ['instance_admin'] });
    client.setQueryData(['app-info'], mockAppInfo);
    client.setQueryData(['day-summary', date, petId], empty ? { ...mockEmptyDaySummary, local_date: date } : { ...mockDaySummary, local_date: date });
    client.setQueryData(['nutrition-records-day', date, petId], empty ? [] : mockNutritionRecords);
    client.setQueryData(['nutrition-schedules', petId], mockNutritionSchedules);
    client.setQueryData(['nutrition-best-fluid-day', date, petId], empty ? null : mockBestFluidDay);

    return (
      <MemoryRouter>
        <QueryClientProvider client={client}>
          <DisplaySettingsProvider>
            <SelectedPetProvider initialPetId={petId}>
              <Story />
            </SelectedPetProvider>
          </DisplaySettingsProvider>
        </QueryClientProvider>
      </MemoryRouter>
    );
  };
}

interface AnalyticsPageDecoratorOptions {
  empty?: boolean;
  petId?: string;
  loading?: boolean;
  error?: boolean;
}

export function withAnalyticsPage({
  empty = false,
  petId = mockPetId,
  loading = false,
  error = false,
}: AnalyticsPageDecoratorOptions = {}): Decorator {
  return function AnalyticsPageDecorator(Story) {
    const client = makeMockClient();

    client.setQueryData(['pets'], mockPets);
    client.setQueryData(['me'], { subject: 'dev', email: null, name: 'Dev', display_name: 'Dev', kind: 'dev', scopes: [], roles: ['instance_admin'] });
    client.setQueryData(['app-info'], mockAppInfo);

    // Pre-populate all period variants the page may request (7d, 14d, 30d, 90d)
    const today = localToday();
    const summary = empty ? mockEmptyRangeSummary : mockRangeSummary;

    if (loading) {
      const pending = () => new Promise(() => {});
      for (const days of [7, 14, 30, 90]) {
        const from = shiftDate(today, -(days - 1));
        client.setQueryDefaults(['nutrition-analytics', from, today, petId], { queryFn: pending });
      }
    } else if (error) {
      const fail = () => Promise.reject(new Error('Unable to load analytics.'));
      for (const days of [7, 14, 30, 90]) {
        const from = shiftDate(today, -(days - 1));
        client.setQueryDefaults(['nutrition-analytics', from, today, petId], { queryFn: fail });
      }
    } else {
      for (const days of [7, 14, 30, 90]) {
        const from = shiftDate(today, -(days - 1));
        client.setQueryData(['nutrition-analytics', from, today, petId], summary);
      }
    }

    return (
      <QueryClientProvider client={client}>
        <SelectedPetProvider initialPetId={petId}>
          <Story />
        </SelectedPetProvider>
      </QueryClientProvider>
    );
  };
}

export function withAnalyticsPageForPet(petId = mockPetId): Decorator {
  return withAnalyticsPage({ petId });
}

// ── Elimination decorators ───────────────────────────────────────────────────

export function withEliminationDayPanel(
  date: string,
  petId: string,
  empty = false,
  options?: { recordsOverride?: typeof mockEliminationRecords; routeHash?: string },
): Decorator {
  return function EliminationDayDecorator(Story) {
    const client = makeMockClient();
    client.setQueryData(['pets'], mockPets);
    client.setQueryData(['me'], { subject: 'dev', email: null, name: 'Dev', display_name: 'Dev', kind: 'dev', scopes: [], roles: ['instance_admin'] });
    client.setQueryData(['app-info'], mockAppInfo);
    const records = options?.recordsOverride
      ?? (empty ? [] : mockEliminationRecords.map((r) => ({ ...r, local_date: date })));
    client.setQueryData(['elimination-records-day', date, petId], records);
    client.setQueryData(
      ['day-summary', date, petId],
      empty ? { ...mockEmptyDaySummary, local_date: date } : { ...mockDaySummary, local_date: date },
    );

    const path = `/elimination/${date}`;
    const initialEntry = options?.routeHash
      ? { pathname: path, hash: options.routeHash }
      : path;

    return (
      <MemoryRouter initialEntries={[initialEntry]}>
        <QueryClientProvider client={client}>
          <DisplaySettingsProvider>
            <SelectedPetProvider initialPetId={petId}>
              <Story />
            </SelectedPetProvider>
          </DisplaySettingsProvider>
        </QueryClientProvider>
      </MemoryRouter>
    );
  };
}

export function withEliminationJournalPage(
  date: string,
  options?: { empty?: boolean; routeHash?: string },
): Decorator {
  return function EliminationJournalDecorator(Story) {
    const client = makeMockClient();
    client.setQueryData(['pets'], mockPets);
    client.setQueryData(['me'], { subject: 'dev', email: null, name: 'Dev', display_name: 'Dev', kind: 'dev', scopes: [], roles: ['instance_admin'] });
    client.setQueryData(['app-info'], mockAppInfo);
    client.setQueryData(
      ['elimination-records-day', date, mockPetId],
      options?.empty ? [] : mockEliminationRecords.map((r) => ({ ...r, local_date: date })),
    );
    const month = date.slice(0, 7);
    client.setQueryData(['elimination-calendar', month, mockPetId], options?.empty ? [] : [mockEliminationDaySummary]);
    client.setQueryData(['notifications-unread-count'], { count: 1 });

    const path = date === localToday() ? '/elimination' : `/elimination/${date}`;
    const initialEntry = options?.routeHash
      ? { pathname: path, hash: options.routeHash }
      : path;

    return (
      <MemoryRouter initialEntries={[initialEntry]}>
        <QueryClientProvider client={client}>
          <DisplaySettingsProvider>
            <SelectedPetProvider initialPetId={mockPetId}>
              <Routes>
                <Route path="/elimination/:date?" element={<Story />} />
              </Routes>
            </SelectedPetProvider>
          </DisplaySettingsProvider>
        </QueryClientProvider>
      </MemoryRouter>
    );
  };
}

export function withNotificationCenter(options?: {
  unreadCount?: number;
  notifications?: typeof mockNotifications;
}): Decorator {
  return function NotificationCenterDecorator(Story) {
    const client = makeMockClient();
    const notifications = options?.notifications ?? mockNotifications;
    client.setQueryData(['notifications-unread-count'], { count: options?.unreadCount ?? 1 });
    client.setQueryData(['notifications'], notifications);
    client.setQueryData(['pets'], mockPets);
    client.setQueryData(['me'], { subject: 'dev', email: null, name: 'Dev', display_name: 'Dev', kind: 'dev', scopes: [], roles: ['instance_admin'] });

    return (
      <MemoryRouter>
        <QueryClientProvider client={client}>
          <SelectedPetProvider initialPetId={mockPetId}>
            <div style={{ minHeight: '24rem' }}>
              <Story />
            </div>
          </SelectedPetProvider>
        </QueryClientProvider>
      </MemoryRouter>
    );
  };
}

interface EliminationAnalyticsDecoratorOptions {
  empty?: boolean;
  petId?: string;
  loading?: boolean;
  error?: boolean;
  /** Which duration series appear in analytics charts/cards. */
  durationVariant?: 'both' | 'wee-only' | 'poo-only';
}

export function withEliminationAnalyticsPage({
  empty = false,
  petId = mockPetId,
  loading = false,
  error = false,
  durationVariant = 'both',
}: EliminationAnalyticsDecoratorOptions = {}): Decorator {
  return function EliminationAnalyticsDecorator(Story) {
    const client = makeMockClient();
    client.setQueryData(['pets'], mockPets);
    client.setQueryData(['me'], { subject: 'dev', email: null, name: 'Dev', display_name: 'Dev', kind: 'dev', scopes: [], roles: ['instance_admin'] });
    client.setQueryData(['app-info'], mockAppInfo);

    const today = localToday();
    const emptyRangeSummary = { ...mockEliminationRangeSummary, daily_summaries: [], type_totals: {}, avg_per_day: 0, p50_per_day: 0, p90_per_day: 0, p99_per_day: 0 };
    let summary = empty ? emptyRangeSummary : mockEliminationRangeSummary;
    if (!empty && durationVariant === 'wee-only') {
      summary = mockEliminationRangeSummaryWeeOnly();
    } else if (!empty && durationVariant === 'poo-only') {
      summary = mockEliminationRangeSummaryPooOnly();
    }

    if (loading) {
      const pending = () => new Promise(() => {});
      for (const days of [7, 14, 30, 90]) {
        const from = shiftDate(today, -(days - 1));
        client.setQueryDefaults(['elimination-analytics', from, today, petId], { queryFn: pending });
      }
    } else if (error) {
      const fail = () => Promise.reject(new Error('Unable to load analytics.'));
      for (const days of [7, 14, 30, 90]) {
        const from = shiftDate(today, -(days - 1));
        client.setQueryDefaults(['elimination-analytics', from, today, petId], { queryFn: fail });
      }
    } else {
      for (const days of [7, 14, 30, 90]) {
        const from = shiftDate(today, -(days - 1));
        client.setQueryData(['elimination-analytics', from, today, petId], summary);
      }
    }

    return (
      <QueryClientProvider client={client}>
        <SelectedPetProvider initialPetId={petId}>
          <Story />
        </SelectedPetProvider>
      </QueryClientProvider>
    );
  };
}

// ── Pet info page decorator ──────────────────────────────────────────────────

export function withPetInfoPage(petId = mockPetId, withWeights = true, autoTagEnabled = false): Decorator {
  return function PetInfoDecorator(Story) {
    const client = makeMockClient();
    const pet = mockPets.find((p) => p.id === petId) ?? mockPets[0];
    const petData = autoTagEnabled
      ? { ...pet, elimination_auto_categorize_by_duration: true }
      : pet;
    const weightDateFrom = shiftDate(localToday(), -29);
    client.setQueryData(['pets'], mockPets.map((p) => (p.id === petData.id ? petData : p)));
    client.setQueryData(['pets', petId], petData);
    for (const item of mockPets) {
      client.setQueryData(['pet-settings', item.id, 'ckd_monitoring'], { enabled: false });
    }
    for (const other of mockPets.filter((item) => item.id !== petId)) {
      client.setQueryData(['pets', other.id], other);
      client.setQueryData(['weight-records', other.id, weightDateFrom], []);
    }
    client.setQueryData(['me'], { subject: 'dev', email: null, name: 'Dev', display_name: 'Dev', kind: 'dev', scopes: [], roles: ['instance_admin'] });
    client.setQueryData(['app-info'], mockAppInfo);
    client.setQueryData(
      ['weight-records', petId, weightDateFrom],
      withWeights ? mockWeightRecords.map((r) => ({ ...r, pet_id: petId })) : [],
    );
    if (autoTagEnabled) {
      client.setQueryData(['elimination-classifier-status', petId], mockEliminationClassifierStatus);
    }

    return (
      <MemoryRouter initialEntries={[`/pets/${petId}`]}>
        <QueryClientProvider client={client}>
          <SelectedPetProvider initialPetId={petId}>
            <Routes>
              <Route path="/pets/:id" element={<Story />} />
            </Routes>
          </SelectedPetProvider>
        </QueryClientProvider>
      </MemoryRouter>
    );
  };
}

export function withPetsPage(options?: { empty?: boolean }): Decorator {
  return function PetsPageDecorator(Story) {
    const client = makeMockClient();
    client.setQueryData(['pets'], options?.empty ? [] : mockPets);
    client.setQueryData(['me'], { subject: 'dev', email: null, name: 'Dev', display_name: 'Dev', kind: 'dev', scopes: [], roles: ['instance_admin'] });
    client.setQueryData(['app-info'], mockAppInfo);

    return (
      <MemoryRouter initialEntries={['/pets']}>
        <QueryClientProvider client={client}>
          <SelectedPetProvider>
            <Story />
          </SelectedPetProvider>
        </QueryClientProvider>
      </MemoryRouter>
    );
  };
}

export function withSchedulesPage(options?: { empty?: boolean }): Decorator {
  return function SchedulesPageDecorator(Story) {
    const client = makeMockClient();
    client.setQueryData(['pets'], mockPets);
    client.setQueryData(['me'], { subject: 'dev', email: null, name: 'Dev', display_name: 'Dev', kind: 'dev', scopes: [], roles: ['instance_admin'] });
    client.setQueryData(['app-info'], mockAppInfo);
    client.setQueryData(['nutrition-schedules', mockPetId], options?.empty ? [] : mockNutritionSchedules);

    return (
      <MemoryRouter initialEntries={['/nutrition/schedules']}>
        <QueryClientProvider client={client}>
          <SelectedPetProvider initialPetId={mockPetId}>
            <Story />
          </SelectedPetProvider>
        </QueryClientProvider>
      </MemoryRouter>
    );
  };
}

// ── Health page decorator ────────────────────────────────────────────────────

interface WithHealthPageOptions {
  petId?: string;
  loading?: boolean;
  empty?: boolean;
  longHistory?: boolean;
  dense?: boolean;
}

export function withHealthPage({ petId = mockPetId, loading = false, empty = false, longHistory = false, dense = false }: WithHealthPageOptions = {}): Decorator {
  return function HealthDecorator(Story) {
    const client = makeMockClient();
    client.setQueryData(['pets'], mockPets);
    client.setQueryData(['me'], { subject: 'dev', email: null, name: 'Dev', display_name: 'Dev', kind: 'dev', scopes: [], roles: ['instance_admin'] });
    client.setQueryData(['app-info'], mockAppInfo);

    if (loading) {
      const pending = () => new Promise(() => {});
      client.setQueryDefaults(['weight-records', petId], { queryFn: pending });
      client.setQueryDefaults(['weight-tags', petId], { queryFn: pending });
      client.setQueryDefaults(['weight-summary'], { queryFn: pending });
      client.setQueryDefaults(['health-state-records', petId], { queryFn: pending });
      client.setQueryDefaults(['health-state-chart', petId], { queryFn: pending });
      client.setQueryDefaults(['med-daily', petId], { queryFn: pending });
      client.setQueryDefaults(['med-assignments', petId], { queryFn: pending });
      client.setQueryDefaults(['med-bundles', petId], { queryFn: pending });
    } else {
      const petRecords = empty ? [] : mockWeightRecords.map((r) => ({ ...r, pet_id: petId }));
      const tagCounts = (() => {
        const counts = new Map<string, { tag: string; count: number }>();
        for (const record of petRecords) {
          const seen = new Set<string>();
          for (const tag of tagsForWeightNote(record.note)) {
            const key = tag.toLowerCase();
            if (seen.has(key)) continue;
            seen.add(key);
            const existing = counts.get(key);
            if (existing) existing.count += 1;
            else counts.set(key, { tag, count: 1 });
          }
        }
        return [...counts.values()].sort((a, b) => b.count - a.count || a.tag.localeCompare(b.tag));
      })();

      client.setQueryData(['weight-records', petId, ''], petRecords);
      client.setQueryData(['weight-tags', petId], tagCounts);

      const todayStr = localToday();
      const thirtyFrom = shiftDate(todayStr, -29);
      const ninetyFrom = shiftDate(todayStr, -89);
      const yearFrom = shiftDate(todayStr, -364);
      const summaryData = (buckets: typeof mockWeightSummaryDaily) =>
        empty ? [] : buckets.map((b) => ({ ...b }));
      const thirtyDay = dense ? mockWeightSummaryDenseDaily : mockWeightSummaryDaily;
      const ninetyDay = dense ? mockWeightSummaryDenseWeekly : mockWeightSummaryWeekly;
      const longSpan = longHistory || dense ? mockWeightSummaryMonthly : mockWeightSummaryWeekly;

      client.setQueryData(['weight-summary', thirtyFrom, todayStr, 'daily', 'tag', petId], summaryData(thirtyDay));
      client.setQueryData(['weight-summary', ninetyFrom, todayStr, 'weekly', 'tag', petId], summaryData(ninetyDay));
      client.setQueryData(['weight-summary', yearFrom, todayStr, 'monthly', 'tag', petId], summaryData(longSpan));
      client.setQueryData(['weight-summary', 'all', todayStr, 'monthly', 'tag', petId], summaryData(longSpan));

      client.setQueryData(
        ['health-state-records', petId],
        empty ? [] : mockHealthStateRecords.map((r) => ({ ...r, pet_id: petId })),
      );

      const chartRecords = empty ? [] : mockHealthStateRecords.map((r) => ({ ...r, pet_id: petId }));
      client.setQueryData(['health-state-chart', petId, thirtyFrom, todayStr, 'daily'], chartRecords);
      client.setQueryData(['health-state-chart', petId, ninetyFrom, todayStr, 'daily'], chartRecords);
      client.setQueryData(['health-state-chart', petId, yearFrom, todayStr, 'weekly'], chartRecords);
      client.setQueryData(['health-state-chart', petId, 'all', todayStr, 'weekly'], chartRecords);

      client.setQueryData(
        ['med-daily', petId, todayStr],
        empty ? [] : mockDailyMedAssignments.map((d) => ({
          ...d,
          medication: { ...d.medication, pet_id: petId },
          assignment: { ...d.assignment, pet_id: petId },
        })),
      );
      client.setQueryData(
        ['med-assignments', petId],
        empty ? [] : mockMedAssignments.map((assignment) => ({ ...assignment, pet_id: petId })),
      );
      client.setQueryData(
        ['med-bundles', petId],
        empty ? [] : mockMedBundles.map((bundle) => ({ ...bundle, pet_id: petId })),
      );
    }

    return (
      <MemoryRouter initialEntries={['/health']}>
        <QueryClientProvider client={client}>
          <SelectedPetProvider initialPetId={petId}>
            <Story />
          </SelectedPetProvider>
        </QueryClientProvider>
      </MemoryRouter>
    );
  };
}

const API_TOKEN_STUB = 'pm_api_storybook000000000000000000000000000000000000000000000000000000';

interface WithSettingsOptions {
  admin?: boolean;
  scopes?: Scope[];
  oidc?: 'empty' | 'configured';
  telegram?: 'empty' | 'configured';
  tokens?: 'empty' | 'populated';
  loading?: boolean;
  newToken?: boolean;
  /** Simulate the browser having stored an API token (shows the "using device token" banner). */
  usingApiToken?: boolean;
}

export function withSettings({
  admin = true,
  scopes = ['all'],
  oidc = 'configured',
  telegram = 'configured',
  tokens = 'populated',
  loading = false,
  newToken = false,
  usingApiToken = false,
}: WithSettingsOptions = {}): Decorator {
  return function SettingsDecorator(Story) {
    const client = makeMockClient();
    client.setQueryData(['me'], { subject: 'settings-user', email: null, name: 'User', display_name: 'User', kind: usingApiToken ? 'api_token' : 'oidc', scopes, roles: admin ? ['instance_admin'] : [] });
    client.setQueryData(['instance-api-tokens', 1, ''], {
      items: admin ? mockInstanceApiTokens : [], page: 1, page_size: 10, total_owners: admin ? 2 : 0,
    });

    // Seed localStorage so SettingsPage's `usingApiToken` branch renders correctly.
    if (usingApiToken) {
      localStorage.setItem('pm_id_token', API_TOKEN_STUB);
    } else {
      localStorage.removeItem('pm_id_token');
    }

    if (newToken) {
      client.setQueryDefaults(['create-token-mock'], { queryFn: () => Promise.resolve(mockCreatedToken) });
    }

    if (loading) {
      const pending = () => new Promise(() => {});
      client.setQueryDefaults(['user-settings', 'display'], { queryFn: pending });
      client.setQueryDefaults(['settings-oidc'], { queryFn: pending });
      client.setQueryDefaults(['settings-telegram'], { queryFn: pending });
      client.setQueryDefaults(['api-tokens'], { queryFn: pending });
    } else {
      client.setQueryData(['settings-oidc'], oidc === 'configured' ? mockOidcConfigured : mockOidcEmpty);
      client.setQueryData(['settings-telegram'], telegram === 'configured' ? mockTelegramConfigured : mockTelegramEmpty);
      client.setQueryData(['api-tokens'], tokens === 'populated' ? mockApiTokens : []);
      client.setQueryData(['app-info'], mockAppInfo);
    }

    return (
      <QueryClientProvider client={client}>
        <Story />
      </QueryClientProvider>
    );
  };
}

// ── Overview page decorator ──────────────────────────────────────────────────

interface WithOverviewPageOptions {
  petId?: string;
  empty?: boolean;
  ckdEnabled?: boolean;
}

export function withOverviewPage({
  petId = mockPetId,
  empty = false,
  ckdEnabled = false,
}: WithOverviewPageOptions = {}): Decorator {
  return function OverviewPageDecorator(Story) {
    const client = makeMockClient();
    const today = localToday();
    const weightStatsFrom = shiftDate(today, -29);

    client.setQueryData(['pets'], mockPets);
    client.setQueryData(['me'], { subject: 'dev', email: null, name: 'Dev', display_name: 'Dev', kind: 'dev', scopes: [], roles: ['instance_admin'] });
    client.setQueryData(['app-info'], mockAppInfo);
    client.setQueryData(
      ['day-summary', today, petId],
      empty ? { ...mockEmptyDaySummary, local_date: today } : { ...mockDaySummary, local_date: today },
    );
    client.setQueryData(
      ['elimination-records-day', today, petId],
      empty ? [] : mockEliminationRecords,
    );
    client.setQueryData(
      ['weight-stats', petId, weightStatsFrom, today],
      empty
        ? { latest_kg: null, latest_date: null, avg_kg: null, count: 0 }
        : { latest_kg: 4.22, latest_date: '2024-06-15', avg_kg: 4.19, count: 4 },
    );
    client.setQueryData(
      ['health-state-records', petId],
      empty ? [] : mockHealthStateRecords.map((r) => ({ ...r, pet_id: petId })),
    );

    client.setQueryData(['pet-settings', petId, 'ckd_monitoring'], { enabled: ckdEnabled });
    client.setQueryData(['ckd-status', petId], mockCkdStatus());

    return (
      <MemoryRouter initialEntries={['/']}>
        <QueryClientProvider client={client}>
          <DisplaySettingsProvider>
            <SelectedPetProvider initialPetId={petId}>
              <Story />
            </SelectedPetProvider>
          </DisplaySettingsProvider>
        </QueryClientProvider>
      </MemoryRouter>
    );
  };
}

// ── CKD widget decorator ─────────────────────────────────────────────────────

export function withCkdStatus(
  intakes: Pick<CkdStatus, 'liquid' | 'food'>,
  { enabled = true, failed = false }: { enabled?: boolean; failed?: boolean } = {},
): Decorator {
  return function CkdStatusDecorator(Story) {
    const client = makeMockClient();
    const queryKey = ['ckd-status', mockPetId];
    client.setQueryData(['pet-settings', mockPetId, 'ckd_monitoring'], { enabled });
    client.setQueryData(queryKey, { ...mockCkdStatus(), ...intakes });
    if (failed) {
      client.getQueryCache().find({ queryKey })!.setState({ status: 'error', error: new Error('offline') });
    }
    return (
      <QueryClientProvider client={client}>
        <DisplaySettingsProvider>
          <Story />
        </DisplaySettingsProvider>
      </QueryClientProvider>
    );
  };
}

export function withPetMonitoring(enabled: boolean): Decorator {
  return function PetMonitoringDecorator(Story) {
    // Kept across re-renders so a toggled value is not re-seeded.
    const [client] = useState(() => {
      const seeded = makeMockClient();
      seeded.setQueryData(['pet-settings', mockPetId, 'ckd_monitoring'], { enabled });
      return seeded;
    });
    return (
      <QueryClientProvider client={client}>
        <Story />
      </QueryClientProvider>
    );
  };
}
