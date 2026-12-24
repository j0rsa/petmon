import type { CkdStatus } from '../api/ckd';
import { localToday, shiftDate } from '../lib/dates';
import type { BestFluidDay, Category, NutritionDaySummary, NutritionRangeSummary, NutritionRecord, NutritionSchedule, Pet } from '../types';
import type { DayNutritionHighlight, DayEliminationHighlight } from '../types/pillars';
import type { AppInfo } from '../api/info';
import type { ApiTokenAdminPublic, ApiTokenCreated, ApiTokenPublic, OidcConfigPublic, TelegramConfigPublic } from '../api/settings';
import { DEFAULT_CUMULATIVE_FLUID_CHART_SETTINGS, DEFAULT_DEVELOPER_MODE_SETTINGS, DEFAULT_NUTRITION_CALENDAR_SETTINGS, DEFAULT_USER_DISPLAY_SETTINGS, type DeveloperModeSettings, type UserDisplaySettings } from '../api/userSettings';
import type { EliminationRecord, EliminationDailySummary, EliminationRangeSummary, EliminationDurationProfile, EliminationClassifierStatus } from '../api/elimination';
import type { NotificationItem } from '../api/notifications';
import type { WeightRecord, WeightSummaryBucket } from '../api/weight';
import type { HealthStateRecord } from '../api/healthState';
import type {
  DailyMedAssignment,
  MedAssignment,
  MedBundle,
  MedFormulation,
  Medication,
} from '../api/medications';

export const mockPetId = '550e8400-e29b-41d4-a716-446655440000';

export const mockPets: Pet[] = [
  {
    id: mockPetId,
    name: 'Mittens',
    species: 'cat',
    status: 'active',
    breed: 'British Shorthair',
    birth_date: '2020-03-15',
    blood_type: 'A',
    color: '#c4a882',
    feeding_notes: 'Prefers wet food in the morning.',
    elimination_auto_categorize_by_duration: false,
    created_at: '2024-01-01T00:00:00Z',
    updated_at: '2024-01-01T00:00:00Z',
  },
  {
    id: '6ba7b810-9dad-11d1-80b4-00c04fd430c8',
    name: 'Rex',
    species: 'dog',
    status: 'active',
    breed: 'Golden Retriever',
    birth_date: '2019-07-22',
    color: '#8b6f47',
    elimination_auto_categorize_by_duration: false,
    created_at: '2024-01-01T00:00:00Z',
    updated_at: '2024-01-01T00:00:00Z',
  },
];

// 14 entries matching the reference screenshot: 7 wet_food + 7 liquids pairs
// liquids total: 12+13+12+13+12+15+17 = 94 ml
// wet_food total: 15+16+17+13+12+16+20 = 109 g  → fluid from food ≈ 84 ml  → total ~178 ml
export const mockNutritionRecords: NutritionRecord[] = [
  { id: 'rec-01', pet_id: mockPetId, occurred_at: '2024-06-15T03:12:00Z', local_date: '2024-06-15', category: 'liquids',  amount: 12, unit: 'ml', source_type: 'telegram', created_at: '2024-06-15T03:12:00Z', updated_at: '2024-06-15T03:12:00Z' },
  { id: 'rec-02', pet_id: mockPetId, occurred_at: '2024-06-15T03:13:00Z', local_date: '2024-06-15', category: 'wet_food', amount: 15, unit: 'g',  note: 'chicken pate', source_type: 'telegram', created_at: '2024-06-15T03:13:00Z', updated_at: '2024-06-15T03:13:00Z' },
  { id: 'rec-03', pet_id: mockPetId, occurred_at: '2024-06-15T05:40:00Z', local_date: '2024-06-15', category: 'liquids',  amount: 13, unit: 'ml', source_type: 'telegram', created_at: '2024-06-15T05:40:00Z', updated_at: '2024-06-15T05:40:00Z' },
  { id: 'rec-04', pet_id: mockPetId, occurred_at: '2024-06-15T05:40:00Z', local_date: '2024-06-15', category: 'wet_food', amount: 16, unit: 'g',  source_type: 'telegram', created_at: '2024-06-15T05:40:00Z', updated_at: '2024-06-15T05:40:00Z' },
  { id: 'rec-05', pet_id: mockPetId, occurred_at: '2024-06-15T08:16:00Z', local_date: '2024-06-15', category: 'liquids',  amount: 12, unit: 'ml', source_type: 'telegram', created_at: '2024-06-15T08:16:00Z', updated_at: '2024-06-15T08:16:00Z' },
  { id: 'rec-06', pet_id: mockPetId, occurred_at: '2024-06-15T08:16:00Z', local_date: '2024-06-15', category: 'wet_food', amount: 17, unit: 'g',  source_type: 'telegram', created_at: '2024-06-15T08:16:00Z', updated_at: '2024-06-15T08:16:00Z' },
  { id: 'rec-07', pet_id: mockPetId, occurred_at: '2024-06-15T10:45:00Z', local_date: '2024-06-15', category: 'liquids',  amount: 13, unit: 'ml', source_type: 'telegram', created_at: '2024-06-15T10:45:00Z', updated_at: '2024-06-15T10:45:00Z' },
  { id: 'rec-08', pet_id: mockPetId, occurred_at: '2024-06-15T10:45:00Z', local_date: '2024-06-15', category: 'wet_food', amount: 13, unit: 'g',  source_type: 'telegram', created_at: '2024-06-15T10:45:00Z', updated_at: '2024-06-15T10:45:00Z' },
  { id: 'rec-09', pet_id: mockPetId, occurred_at: '2024-06-15T15:13:00Z', local_date: '2024-06-15', category: 'liquids',  amount: 12, unit: 'ml', source_type: 'telegram', created_at: '2024-06-15T15:13:00Z', updated_at: '2024-06-15T15:13:00Z' },
  { id: 'rec-10', pet_id: mockPetId, occurred_at: '2024-06-15T15:13:00Z', local_date: '2024-06-15', category: 'wet_food', amount: 12, unit: 'g',  source_type: 'telegram', created_at: '2024-06-15T15:13:00Z', updated_at: '2024-06-15T15:13:00Z' },
  { id: 'rec-11', pet_id: mockPetId, occurred_at: '2024-06-15T16:11:00Z', local_date: '2024-06-15', category: 'liquids',  amount: 15, unit: 'ml', source_type: 'telegram', created_at: '2024-06-15T16:11:00Z', updated_at: '2024-06-15T16:11:00Z' },
  { id: 'rec-12', pet_id: mockPetId, occurred_at: '2024-06-15T19:11:00Z', local_date: '2024-06-15', category: 'wet_food', amount: 16, unit: 'g',  source_type: 'telegram', created_at: '2024-06-15T19:11:00Z', updated_at: '2024-06-15T19:11:00Z' },
  { id: 'rec-13', pet_id: mockPetId, occurred_at: '2024-06-15T21:05:00Z', local_date: '2024-06-15', category: 'liquids',  amount: 17, unit: 'ml', source_type: 'telegram', created_at: '2024-06-15T21:05:00Z', updated_at: '2024-06-15T21:05:00Z' },
  { id: 'rec-14', pet_id: mockPetId, occurred_at: '2024-06-15T21:05:00Z', local_date: '2024-06-15', category: 'wet_food', amount: 20, unit: 'g',  source_type: 'telegram', created_at: '2024-06-15T21:05:00Z', updated_at: '2024-06-15T21:05:00Z' },
];

export const mockDaySummary: NutritionDaySummary = {
  local_date: '2024-06-15',
  records: mockNutritionRecords,
  totals_by_category: {
    wet_food: 109,
    liquids: 94,
    water: 0,
    dry_food: 0,
  },
  note: 'Prednisolone given at 08:16 with food.',
};

export const mockEmptyDaySummary: NutritionDaySummary = {
  local_date: '2024-06-16',
  records: [],
  totals_by_category: {},
};

export const mockAnalyticsDateFrom = shiftDate(localToday(), -6);
export const mockAnalyticsDateTo = localToday();

function mockFluidRecord(
  id: string,
  localDate: string,
  time: string,
  category: Category,
  amount: number,
  petId = mockPetId,
): NutritionRecord {
  const occurredAt = `${localDate}T${time}:00Z`;
  return {
    id,
    pet_id: petId,
    occurred_at: occurredAt,
    local_date: localDate,
    category,
    amount,
    unit: category === 'water' || category === 'liquids' ? 'ml' : 'g',
    source_type: 'manual',
    created_at: occurredAt,
    updated_at: occurredAt,
  };
}

/** Records across the analytics window — focus day matches the cumulative fluid chart prototype. */
export const mockAnalyticsRecords: NutritionRecord[] = [
  // Best water day (excluded from comparison when viewing focus day)
  mockFluidRecord('fluid-best-1', shiftDate(mockAnalyticsDateTo, -2), '06:15', 'water', 35),
  mockFluidRecord('fluid-best-2', shiftDate(mockAnalyticsDateTo, -2), '09:00', 'water', 40),
  mockFluidRecord('fluid-best-3', shiftDate(mockAnalyticsDateTo, -2), '12:30', 'water', 30),
  mockFluidRecord('fluid-best-4', shiftDate(mockAnalyticsDateTo, -2), '18:00', 'water', 25),
  mockFluidRecord('fluid-best-5', shiftDate(mockAnalyticsDateTo, -2), '21:00', 'wet_food', 80),
  // Focus day — step curve for liquids
  mockFluidRecord('fluid-focus-1', mockAnalyticsDateTo, '06:30', 'liquids', 30),
  mockFluidRecord('fluid-focus-2', mockAnalyticsDateTo, '07:00', 'liquids', 25),
  mockFluidRecord('fluid-focus-3', mockAnalyticsDateTo, '08:30', 'liquids', 15),
  mockFluidRecord('fluid-focus-4', mockAnalyticsDateTo, '08:30', 'wet_food', 85),
  mockFluidRecord('fluid-focus-5', mockAnalyticsDateTo, '11:00', 'liquids', 10),
  mockFluidRecord('fluid-focus-6', mockAnalyticsDateTo, '13:30', 'liquids', 15),
  mockFluidRecord('fluid-focus-7', mockAnalyticsDateTo, '19:00', 'dry_food', 15),
  // Earlier range days for bar chart context
  mockFluidRecord('fluid-range-1', mockAnalyticsDateFrom, '08:00', 'wet_food', 78),
  mockFluidRecord('fluid-range-2', mockAnalyticsDateFrom, '12:00', 'water', 42),
  mockFluidRecord('fluid-range-3', shiftDate(mockAnalyticsDateFrom, 1), '08:30', 'wet_food', 85),
  mockFluidRecord('fluid-range-4', shiftDate(mockAnalyticsDateFrom, 1), '12:00', 'water', 50),
];

export const mockNutritionSchedules: NutritionSchedule[] = [
  {
    id: 'sched-1',
    pet_id: mockPetId,
    name: 'Mittens hydration routine',
    active: true,
    notify: false,
    rules_json: JSON.stringify({
      type: 'liquid',
      windows: [
        { from: '06:00', min: 12, max: 15, note: 'First morning liquid, gentle start' },
        { from: '08:30', min: 12, max: 15, note: 'Good second portion' },
        { from: '11:00', min: 10, max: 13, note: 'Midday support' },
        { from: '13:30', min: 10, max: 13, note: 'Keep it steady' },
        { from: '15:30', min: 12, max: 15, note: 'Important afternoon portion' },
        { from: '17:30', min: 10, max: 13, note: 'Before the fasting window' },
        { from: '22:00', min: 8, max: 15, note: 'With prednisolone, if she accepts' },
      ],
    }),
    created_at: '2024-01-01T00:00:00Z',
    updated_at: '2024-01-01T00:00:00Z',
  },
  {
    id: 'sched-food',
    pet_id: mockPetId,
    name: 'Wet food plan',
    active: true,
    notify: true,
    rules_json: JSON.stringify({
      type: 'food',
      windows: [
        { from: '07:30', min: 40, max: 50, note: 'Breakfast' },
        { from: '18:00', min: 40, max: 50, note: 'Dinner' },
      ],
    }),
    created_at: '2024-01-01T00:00:00Z',
    updated_at: '2024-01-01T00:00:00Z',
  },
];

export const mockRangeSummary: NutritionRangeSummary = {
  date_from: mockAnalyticsDateFrom,
  date_to: mockAnalyticsDateTo,
  daily_totals: [
    { local_date: mockAnalyticsDateFrom, pet_id: mockPetId, category: 'wet_food', total_amount: 78, record_count: 2 },
    { local_date: mockAnalyticsDateFrom, pet_id: mockPetId, category: 'water', total_amount: 42, record_count: 1 },
    { local_date: mockAnalyticsDateFrom, pet_id: mockPetId, category: 'dry_food', total_amount: 14, record_count: 1 },
    { local_date: shiftDate(mockAnalyticsDateFrom, 1), pet_id: mockPetId, category: 'wet_food', total_amount: 85, record_count: 2 },
    { local_date: shiftDate(mockAnalyticsDateFrom, 1), pet_id: mockPetId, category: 'water', total_amount: 50, record_count: 2 },
    { local_date: shiftDate(mockAnalyticsDateFrom, 1), pet_id: mockPetId, category: 'liquids', total_amount: 4, record_count: 1 },
    { local_date: shiftDate(mockAnalyticsDateFrom, 2), pet_id: mockPetId, category: 'wet_food', total_amount: 80, record_count: 2 },
    { local_date: shiftDate(mockAnalyticsDateFrom, 2), pet_id: mockPetId, category: 'dry_food', total_amount: 16, record_count: 1 },
    { local_date: shiftDate(mockAnalyticsDateFrom, 3), pet_id: mockPetId, category: 'wet_food', total_amount: 72, record_count: 1 },
    { local_date: shiftDate(mockAnalyticsDateFrom, 3), pet_id: mockPetId, category: 'water', total_amount: 55, record_count: 2 },
    { local_date: shiftDate(mockAnalyticsDateFrom, 4), pet_id: mockPetId, category: 'wet_food', total_amount: 88, record_count: 2 },
    { local_date: shiftDate(mockAnalyticsDateFrom, 4), pet_id: mockPetId, category: 'water', total_amount: 48, record_count: 1 },
    { local_date: shiftDate(mockAnalyticsDateFrom, 4), pet_id: mockPetId, category: 'liquids', total_amount: 6, record_count: 1 },
    { local_date: shiftDate(mockAnalyticsDateFrom, 5), pet_id: mockPetId, category: 'wet_food', total_amount: 83, record_count: 2 },
    { local_date: shiftDate(mockAnalyticsDateFrom, 5), pet_id: mockPetId, category: 'dry_food', total_amount: 12, record_count: 1 },
    { local_date: mockAnalyticsDateTo, pet_id: mockPetId, category: 'wet_food', total_amount: 90, record_count: 2 },
    { local_date: mockAnalyticsDateTo, pet_id: mockPetId, category: 'water', total_amount: 60, record_count: 2 },
    { local_date: mockAnalyticsDateTo, pet_id: mockPetId, category: 'dry_food', total_amount: 15, record_count: 1 },
  ],
  category_averages: {
    wet_food: 82.3,
    dry_food: 14.3,
    water: 51,
    liquids: 5,
  },
};

export const mockEmptyRangeSummary: NutritionRangeSummary = {
  date_from: mockAnalyticsDateFrom,
  date_to: mockAnalyticsDateTo,
  daily_totals: [],
  category_averages: {
    wet_food: 0,
    dry_food: 0,
    water: 0,
    liquids: 0,
  },
};

export function mockCalendarHighlights(month = '2024-06'): Map<string, DayNutritionHighlight> {
  const map = new Map<string, DayNutritionHighlight>();
  map.set(`${month}-15`, { recordCount: 2, wetFood: 85, water: 20, liquids: 30, dryFood: 0 });
  map.set(`${month}-14`, { recordCount: 3, wetFood: 70, water: 40, liquids: 0, dryFood: 15 });
  map.set(`${month}-10`, { recordCount: 1, wetFood: 0, water: 30, liquids: 0, dryFood: 0 });
  return map;
}

// ── Best fluid day fixture ────────────────────────────────────────────────────

export const mockBestFluidDay: BestFluidDay = {
  local_date: '2024-06-10',
  total_fluid_ml: 142,
  curve: [
    { time: '06:15', cumulative_fluid_ml: 12,  cumulative_liquids_ml: 12  },
    { time: '08:30', cumulative_fluid_ml: 27,  cumulative_liquids_ml: 22  },
    { time: '11:00', cumulative_fluid_ml: 40,  cumulative_liquids_ml: 32  },
    { time: '13:30', cumulative_fluid_ml: 53,  cumulative_liquids_ml: 42  },
    { time: '15:45', cumulative_fluid_ml: 68,  cumulative_liquids_ml: 52  },
    { time: '17:30', cumulative_fluid_ml: 81,  cumulative_liquids_ml: 62  },
    { time: '19:00', cumulative_fluid_ml: 95,  cumulative_liquids_ml: 70  },
    { time: '21:15', cumulative_fluid_ml: 110, cumulative_liquids_ml: 80  },
    { time: '22:30', cumulative_fluid_ml: 142, cumulative_liquids_ml: 95  },
  ],
};

// ── App info fixture ──────────────────────────────────────────────────────────

export const mockAppInfo: AppInfo = {
  timezone: 'UTC',
  version: '0.0.0-storybook',
  git_sha: 'abc1234',
  demo_mode: false,
};

// ── Display settings fixtures ─────────────────────────────────────────────────

export const mockDisplaySettings: UserDisplaySettings = DEFAULT_USER_DISPLAY_SETTINGS;

export const mockNutritionCalendarSettings = DEFAULT_NUTRITION_CALENDAR_SETTINGS;
export const mockCumulativeFluidChartSettings = DEFAULT_CUMULATIVE_FLUID_CHART_SETTINGS;
export const mockDeveloperModeSettings: DeveloperModeSettings = DEFAULT_DEVELOPER_MODE_SETTINGS;

// ── Settings fixtures ─────────────────────────────────────────────────────────

export const mockOidcEmpty: OidcConfigPublic = {
  enabled: false,
  issuer_url: null,
  client_id: null,
  groups_claim: 'groups',
  full_access_group: null,
  readonly_group: null,
};

export const mockOidcConfigured: OidcConfigPublic = {
  enabled: true,
  issuer_url: 'https://sso.example.com',
  client_id: 'petmon-app',
  groups_claim: 'groups',
  full_access_group: 'petmon-admins',
  readonly_group: 'petmon-viewers',
};

export const mockTelegramEmpty: TelegramConfigPublic = {
  enabled: false,
  has_bot_token: false,
};

export const mockTelegramConfigured: TelegramConfigPublic = {
  enabled: true,
  has_bot_token: true,
};

export const mockApiTokens: ApiTokenPublic[] = [
  {
    id: 'tok-1',
    alias: 'mobile-app',
    active: true,
    current: true,
    scopes: ['all'],
    created_by: 'admin',
    created_at: '2025-01-10T09:00:00Z',
    last_used_at: '2025-06-01T14:22:00Z',
  },
  {
    id: 'tok-2',
    alias: null,
    active: true,
    current: false,
    scopes: ['api_read', 'mcp'],
    created_by: null,
    created_at: '2025-03-15T11:30:00Z',
    last_used_at: null,
  },
  {
    id: 'tok-3',
    alias: 'old-script',
    active: false,
    current: false,
    scopes: ['api_write'],
    created_by: 'admin',
    created_at: '2024-11-01T08:00:00Z',
    last_used_at: '2024-12-20T10:00:00Z',
  },
];

export const mockInstanceApiTokens: ApiTokenAdminPublic[] = [
  { ...mockApiTokens[0], owner_subject: 'settings-user' },
  { ...mockApiTokens[1], owner_subject: 'settings-user' },
  { ...mockApiTokens[2], owner_subject: 'other-user', created_by: 'Other user' },
];

export const mockCreatedToken: ApiTokenCreated = {
  id: 'tok-new',
  alias: 'my-device',
  token: 'pm_api_a1b2c3d4e5f6a1b2c3d4e5f6a1b2c3d4e5f6a1b2c3d4e5f6a1b2c3d4e5f6a1b2',
  scopes: ['all'],
  created_at: '2026-06-17T12:00:00Z',
};

// ── Elimination fixtures ──────────────────────────────────────────────────────

const elim_date = '2024-06-15';

export const mockEliminationRecords: EliminationRecord[] = [
  {
    id: 'elim-01', pet_id: mockPetId, occurred_at: `${elim_date}T06:15:00Z`, local_date: elim_date,
    event_type: 'urination', subtype: null, duration_seconds: 45, note: null,
    source_type: 'manual', is_auto_categorized: false, auto_categorize_confidence: null, created_at: `${elim_date}T06:15:00Z`, updated_at: `${elim_date}T06:15:00Z`,
  },
  {
    id: 'elim-02', pet_id: mockPetId, occurred_at: `${elim_date}T08:30:00Z`, local_date: elim_date,
    event_type: 'defecation', subtype: 'normal', duration_seconds: 90, note: 'Normal stool',
    source_type: 'manual', is_auto_categorized: false, auto_categorize_confidence: null, created_at: `${elim_date}T08:30:00Z`, updated_at: `${elim_date}T08:30:00Z`,
  },
  {
    id: 'elim-03', pet_id: mockPetId, occurred_at: `${elim_date}T11:00:00Z`, local_date: elim_date,
    event_type: 'urination', subtype: null, duration_seconds: 60, note: null,
    source_type: 'manual', is_auto_categorized: false, auto_categorize_confidence: null, created_at: `${elim_date}T11:00:00Z`, updated_at: `${elim_date}T11:00:00Z`,
  },
  {
    id: 'elim-04', pet_id: mockPetId, occurred_at: `${elim_date}T14:45:00Z`, local_date: elim_date,
    event_type: 'vomit', subtype: 'bile', duration_seconds: 20, note: 'Yellow bile, small amount',
    source_type: 'manual', is_auto_categorized: false, auto_categorize_confidence: null, created_at: `${elim_date}T14:45:00Z`, updated_at: `${elim_date}T14:45:00Z`,
  },
  {
    id: 'elim-05', pet_id: mockPetId, occurred_at: `${elim_date}T19:20:00Z`, local_date: elim_date,
    event_type: 'urination', subtype: null, duration_seconds: 55, note: null,
    source_type: 'manual', is_auto_categorized: false, auto_categorize_confidence: null, created_at: `${elim_date}T19:20:00Z`, updated_at: `${elim_date}T19:20:00Z`,
  },
];

export const mockEliminationDaySummary: EliminationDailySummary = {
  local_date: elim_date,
  pet_id: mockPetId,
  total_count: 5,
  urination_count: 3,
  defecation_count: 1,
  vomit_count: 1,
  no_output_count: 0,
  general_count: 0,
  has_vomit: true,
  has_no_output: false,
  urination_avg_duration_seconds: 55,
  defecation_avg_duration_seconds: 90,
  general_avg_duration_seconds: null,
};

export function mockEliminationCalendarHighlights(month = '2024-06'): Map<string, DayEliminationHighlight> {
  const map = new Map<string, DayEliminationHighlight>();
  map.set(`${month}-15`, { totalCount: 5, hasVomit: true, hasNoOutput: false, hasDefecation: true, avgDurationSec: 95 });
  map.set(`${month}-14`, { totalCount: 4, hasVomit: false, hasNoOutput: false, hasDefecation: true, avgDurationSec: 72 });
  map.set(`${month}-10`, { totalCount: 3, hasVomit: false, hasNoOutput: false, hasDefecation: false, avgDurationSec: null });
  return map;
}

export const mockEliminationRangeSummary: EliminationRangeSummary = {
  date_from: shiftDate(localToday(), -6),
  date_to: localToday(),
  pet_id: mockPetId,
  daily_summaries: [
    { local_date: shiftDate(localToday(), -6), pet_id: mockPetId, total_count: 4, urination_count: 2, defecation_count: 1, vomit_count: 0, no_output_count: 0, general_count: 1, has_vomit: false, has_no_output: false, urination_avg_duration_seconds: 50, defecation_avg_duration_seconds: 85, general_avg_duration_seconds: 120 },
    { local_date: shiftDate(localToday(), -5), pet_id: mockPetId, total_count: 3, urination_count: 2, defecation_count: 1, vomit_count: 0, no_output_count: 0, general_count: 0, has_vomit: false, has_no_output: false, urination_avg_duration_seconds: null, defecation_avg_duration_seconds: null, general_avg_duration_seconds: null },
    { local_date: shiftDate(localToday(), -4), pet_id: mockPetId, total_count: 5, urination_count: 3, defecation_count: 1, vomit_count: 1, no_output_count: 0, general_count: 0, has_vomit: true, has_no_output: false, urination_avg_duration_seconds: 60, defecation_avg_duration_seconds: 100, general_avg_duration_seconds: null },
    { local_date: shiftDate(localToday(), -3), pet_id: mockPetId, total_count: 4, urination_count: 2, defecation_count: 2, vomit_count: 0, no_output_count: 0, general_count: 0, has_vomit: false, has_no_output: false, urination_avg_duration_seconds: 55, defecation_avg_duration_seconds: 88, general_avg_duration_seconds: null },
    { local_date: shiftDate(localToday(), -2), pet_id: mockPetId, total_count: 6, urination_count: 4, defecation_count: 1, vomit_count: 0, no_output_count: 0, general_count: 1, has_vomit: false, has_no_output: false, urination_avg_duration_seconds: 45, defecation_avg_duration_seconds: 75, general_avg_duration_seconds: 110 },
    { local_date: shiftDate(localToday(), -1), pet_id: mockPetId, total_count: 4, urination_count: 3, defecation_count: 1, vomit_count: 0, no_output_count: 0, general_count: 0, has_vomit: false, has_no_output: false, urination_avg_duration_seconds: null, defecation_avg_duration_seconds: null, general_avg_duration_seconds: null },
    { local_date: localToday(), pet_id: mockPetId, total_count: 5, urination_count: 3, defecation_count: 1, vomit_count: 1, no_output_count: 0, general_count: 0, has_vomit: true, has_no_output: false, urination_avg_duration_seconds: 58, defecation_avg_duration_seconds: 92, general_avg_duration_seconds: null },
  ],
  type_totals: { urination: 19, defecation: 8, vomit: 2, no_output: 0, general: 2 },
  avg_per_day: 4.4,
  p50_per_day: 4.0,
  p90_per_day: 5.8,
  p99_per_day: 6.0,
};

export const mockEliminationDurationProfile: EliminationDurationProfile = {
  pet_id: mockPetId,
  wee: { sample_count: 12, avg_duration_seconds: 52 },
  poo: { sample_count: 8, avg_duration_seconds: 118 },
};

export const mockEliminationDurationProfileSparse: EliminationDurationProfile = {
  pet_id: mockPetId,
  wee: { sample_count: 1, avg_duration_seconds: 52 },
  poo: null,
};

export const mockEliminationClassifierStatus: EliminationClassifierStatus = {
  pet_id: mockPetId,
  enabled: true,
  model: {
    trained_at: '2026-06-01T12:00:00Z',
    sample_count: 142,
    wee_samples: 98,
    poop_samples: 44,
    metrics: { accuracy: 0.91, log_loss: 0.28, ambiguous_rate: 0.08 },
  },
  baselines: {
    p50_wees_per_day: 4,
    p90_wees_per_day: 6,
    p50_poops_per_day: 1,
    p90_poops_per_day: 2,
    wee_duration: { mean: 52, std: 10, median: 48, n: 98 },
    poop_duration: { mean: 118, std: 15, median: 115, n: 44 },
  },
  fallback_active: false,
};

export const mockEliminationClassifierStatusFallback: EliminationClassifierStatus = {
  ...mockEliminationClassifierStatus,
  model: null,
  fallback_active: true,
};

/** Range summary with only wee duration averages populated (poo charts/cards hidden). */
export function mockEliminationRangeSummaryWeeOnly(): EliminationRangeSummary {
  const base = mockEliminationRangeSummary;
  return {
    ...base,
    daily_summaries: base.daily_summaries.map((s) => ({
      ...s,
      defecation_avg_duration_seconds: null,
      general_avg_duration_seconds: null,
    })),
  };
}

/** Range summary with only poo duration averages populated (wee charts/cards hidden). */
export function mockEliminationRangeSummaryPooOnly(): EliminationRangeSummary {
  const base = mockEliminationRangeSummary;
  return {
    ...base,
    daily_summaries: base.daily_summaries.map((s) => ({
      ...s,
      urination_avg_duration_seconds: null,
      general_avg_duration_seconds: null,
    })),
  };
}

export const mockNotifications: NotificationItem[] = [
  {
    id: 'n-1',
    kind: 'elimination.auto_categorize_failed',
    title: 'Visit duration did not match history for Mittens',
    body: 'The logged duration did not match wee or poop patterns — categorize the 2026-06-02 visit manually.',
    link_path: '/elimination/2026-06-02',
    link_hash: 'record-elim-01',
    pet_id: mockPetId,
    pet_name: 'Mittens',
    created_at: new Date(Date.now() - 5 * 60_000).toISOString(),
    read: false,
  },
  {
    id: 'n-feed',
    kind: 'nutrition.feeding_nudge',
    title: 'Time to give some liquid to Mittens.',
    body: 'Mittens hydration routine · 08:30',
    link_path: '/nutrition',
    link_hash: null,
    pet_id: mockPetId,
    pet_name: 'Mittens',
    created_at: new Date(Date.now() - 20 * 60_000).toISOString(),
    read: true,
  },
  {
    id: 'n-2',
    kind: 'elimination.auto_categorize_failed',
    title: 'Could not auto-tag Rex\'s visit',
    body: 'Auto-tagging needs at least two categorized wee and poop visits with durations.',
    link_path: '/elimination/2026-06-01',
    link_hash: 'record-elim-02',
    pet_id: mockPets[1].id,
    pet_name: 'Rex',
    created_at: new Date(Date.now() - 2 * 60 * 60_000).toISOString(),
    read: true,
  },
];

// ── Weight fixtures ───────────────────────────────────────────────────────────

export const mockWeightRecords: WeightRecord[] = [
  {
    id: 'wt-01', pet_id: mockPetId, measured_at: '2024-06-01T09:00:00Z', local_date: '2024-06-01',
    weight_kg: 4.2, note: '#manual Morning weigh-in', source_type: 'manual',
    created_at: '2024-06-01T09:00:00Z',
  },
  {
    id: 'wt-02', pet_id: mockPetId, measured_at: '2024-06-08T09:00:00Z', local_date: '2024-06-08',
    weight_kg: 4.15, note: '#manual', source_type: 'manual',
    created_at: '2024-06-08T09:00:00Z',
  },
  {
    id: 'wt-03', pet_id: mockPetId, measured_at: '2024-06-15T09:00:00Z', local_date: '2024-06-15',
    weight_kg: 4.18, note: '#manual Post vet visit', source_type: 'manual',
    created_at: '2024-06-15T09:00:00Z',
  },
  {
    id: 'wt-04', pet_id: mockPetId, measured_at: '2024-06-15T17:30:00Z', local_date: '2024-06-15',
    weight_kg: 4.22, note: '#Petkit toileting', source_type: 'manual',
    created_at: '2024-06-15T17:30:00Z',
  },
  {
    id: 'wt-05', pet_id: mockPetId, measured_at: '2024-06-15T13:17:00Z', local_date: '2024-06-15',
    weight_kg: 4.73, note: '#Petkit toileting', source_type: 'manual',
    created_at: '2024-06-15T13:17:00Z',
  },
  {
    id: 'wt-06', pet_id: mockPetId, measured_at: '2024-06-15T09:51:00Z', local_date: '2024-06-15',
    weight_kg: 4.72, note: '#Petkit toileting', source_type: 'manual',
    created_at: '2024-06-15T09:51:00Z',
  },
];

export const mockWeightSummaryRaw: WeightSummaryBucket[] = mockWeightRecords.map((r) => ({
  bucket: r.measured_at,
  tag: r.note?.startsWith('#Petkit') ? 'Petkit' : 'manual',
  avg_kg: r.weight_kg,
  min_kg: r.weight_kg,
  max_kg: r.weight_kg,
  count: 1,
}));

export const mockWeightSummaryDaily: WeightSummaryBucket[] = [
  { bucket: '2024-06-01', tag: 'manual', avg_kg: 4.2,  min_kg: 4.2,  max_kg: 4.2,  count: 1 },
  { bucket: '2024-06-08', tag: 'manual', avg_kg: 4.15, min_kg: 4.15, max_kg: 4.15, count: 1 },
  { bucket: '2024-06-15', tag: 'manual', avg_kg: 4.18, min_kg: 4.18, max_kg: 4.18, count: 1 },
  { bucket: '2024-06-15', tag: 'Petkit', avg_kg: 4.22, min_kg: 4.22, max_kg: 4.22, count: 1 },
];

export const mockWeightSummaryWeekly: WeightSummaryBucket[] = [
  { bucket: '2024-04-01', tag: 'manual', avg_kg: 4.30, min_kg: 4.28, max_kg: 4.32, count: 2 },
  { bucket: '2024-04-08', tag: 'manual', avg_kg: 4.27, min_kg: 4.25, max_kg: 4.29, count: 2 },
  { bucket: '2024-04-15', tag: 'manual', avg_kg: 4.24, min_kg: 4.22, max_kg: 4.26, count: 2 },
  { bucket: '2024-04-22', tag: 'manual', avg_kg: 4.21, min_kg: 4.19, max_kg: 4.23, count: 2 },
  { bucket: '2024-04-29', tag: 'manual', avg_kg: 4.19, min_kg: 4.17, max_kg: 4.21, count: 3 },
  { bucket: '2024-05-06', tag: 'Petkit', avg_kg: 4.20, min_kg: 4.18, max_kg: 4.22, count: 12 },
  { bucket: '2024-05-13', tag: 'Petkit', avg_kg: 4.18, min_kg: 4.16, max_kg: 4.20, count: 14 },
  { bucket: '2024-05-20', tag: 'Petkit', avg_kg: 4.19, min_kg: 4.17, max_kg: 4.21, count: 11 },
  { bucket: '2024-05-27', tag: 'Petkit', avg_kg: 4.20, min_kg: 4.18, max_kg: 4.22, count: 13 },
  { bucket: '2024-06-03', tag: 'manual', avg_kg: 4.15, min_kg: 4.15, max_kg: 4.15, count: 1 },
  { bucket: '2024-06-10', tag: 'Petkit', avg_kg: 4.20, min_kg: 4.18, max_kg: 4.22, count: 10 },
];

/** ~13 weekly buckets for a 90d Petkit + occasional manual history. */
export const mockWeightSummaryDenseWeekly: WeightSummaryBucket[] = Array.from({ length: 13 }, (_, i) => {
  const monday = new Date(Date.UTC(2024, 3, 1 + i * 7));
  const bucket = monday.toISOString().slice(0, 10);
  const avg = 4.22 + (i % 5) * 0.015;
  const rows: WeightSummaryBucket[] = [
    { bucket, tag: 'Petkit', avg_kg: avg, min_kg: avg - 0.08, max_kg: avg + 0.1, count: 28 },
  ];
  if (i % 3 === 0) {
    rows.push({ bucket, tag: 'manual', avg_kg: avg - 0.03, min_kg: avg - 0.03, max_kg: avg - 0.03, count: 1 });
  }
  return rows;
}).flat();

/** Year of monthly averages for 1y / all-time. */
export const mockWeightSummaryMonthly: WeightSummaryBucket[] = Array.from({ length: 12 }, (_, i) => {
  const bucket = `2024-${String(i + 1).padStart(2, '0')}-01`;
  const avg = 4.35 - i * 0.012;
  const rows: WeightSummaryBucket[] = [
    { bucket, tag: 'Petkit', avg_kg: avg, min_kg: avg - 0.1, max_kg: avg + 0.08, count: 80 },
  ];
  if (i % 2 === 0) {
    rows.push({ bucket, tag: 'manual', avg_kg: avg - 0.04, min_kg: avg - 0.05, max_kg: avg - 0.02, count: 2 });
  }
  return rows;
}).flat();

/** 30 daily buckets with ~6 Petkit readings/day plus occasional manual — matches dense scale data. */
export const mockWeightSummaryDenseDaily: WeightSummaryBucket[] = Array.from({ length: 30 }, (_, i) => {
  const day = 15 - i;
  const bucket = day > 0 ? `2024-06-${String(day).padStart(2, '0')}` : `2024-05-${String(31 + day).padStart(2, '0')}`;
  const avg = 4.6 + (i % 7) * 0.02;
  const rows: WeightSummaryBucket[] = [
    { bucket, tag: 'Petkit', avg_kg: avg, min_kg: avg - 0.06, max_kg: avg + 0.08, count: 6 },
  ];
  if (i % 5 === 0) {
    rows.push({ bucket, tag: 'manual', avg_kg: avg - 0.04, min_kg: avg - 0.04, max_kg: avg - 0.04, count: 1 });
  }
  return rows;
}).flat();

// ── Health state fixtures ─────────────────────────────────────────────────────

function mockHealthStateRecord(
  id: string,
  daysAgo: number,
  time: string,
  level: HealthStateRecord['level'],
  note: string | null,
): HealthStateRecord {
  const local_date = shiftDate(localToday(), -daysAgo);
  const occurred_at = `${local_date}T${time}Z`;
  return {
    id,
    pet_id: mockPetId,
    occurred_at,
    local_date,
    level,
    note,
    source_type: 'manual',
    created_at: occurred_at,
  };
}

export const mockHealthStateRecords: HealthStateRecord[] = [
  mockHealthStateRecord('hs-01', 7, '09:00:00', 'poor', 'Quiet morning'),
  mockHealthStateRecord('hs-01b', 7, '19:00:00', 'good', 'Picked up in the evening'),
  mockHealthStateRecord('hs-02', 5, '09:00:00', 'good', 'Playful and eating well'),
  mockHealthStateRecord('hs-03', 1, '18:00:00', 'ok', null),
  mockHealthStateRecord('hs-04', 0, '10:30:00', 'amazing', 'Great energy after walk'),
  mockHealthStateRecord('hs-04b', 0, '20:00:00', 'good', 'Settled well overnight'),
];

// ── Medication fixtures ───────────────────────────────────────────────────────

const todayStr = localToday();

export const mockMedications: Medication[] = [
  {
    id: 'med-pill-1',
    pet_id: mockPetId,
    name: 'Prednisolone',
    med_type: 'pill',
    color: '#6366f1',
    emoji: '💊',
    description: null,
    created_at: '2026-01-01T00:00:00Z',
    updated_at: '2026-01-01T00:00:00Z',
  },
  {
    id: 'med-liquid-1',
    pet_id: mockPetId,
    name: 'Metronidazole',
    med_type: 'liquid',
    color: '#f97316',
    emoji: '💧',
    description: null,
    created_at: '2026-01-01T00:00:00Z',
    updated_at: '2026-01-01T00:00:00Z',
  },
  {
    id: 'med-pill-2',
    pet_id: mockPetId,
    name: 'Gabapentin',
    med_type: 'pill',
    color: '#22c55e',
    emoji: '🌙',
    description: null,
    created_at: '2026-01-01T00:00:00Z',
    updated_at: '2026-01-01T00:00:00Z',
  },
];

export const mockMedFormulations: MedFormulation[] = [
  {
    id: 'form-1',
    medication_id: 'med-pill-1',
    tablet_strength_mg: 5,
    pill_shape: 'round',
    liquid_concentration_mg_per_ml: null,
    created_at: '2026-01-01T00:00:00Z',
  },
  {
    id: 'form-2',
    medication_id: 'med-liquid-1',
    tablet_strength_mg: null,
    pill_shape: null,
    liquid_concentration_mg_per_ml: 10,
    created_at: '2026-01-08T00:00:00Z',
  },
  {
    id: 'form-3',
    medication_id: 'med-pill-2',
    tablet_strength_mg: 50,
    pill_shape: 'capsule',
    liquid_concentration_mg_per_ml: null,
    created_at: '2026-01-01T00:00:00Z',
  },
];

export const mockMedAssignments: MedAssignment[] = [
  {
    id: 'assign-1',
    medication_id: 'med-pill-1',
    pet_id: mockPetId,
    formulation_id: 'form-1',
    formulation: mockMedFormulations[0],
    dose_fraction: 'half',
    liquid_dose_ml: null,
    effective_dose_mg: 2.5,
    dose_label: '½ × 5mg = 2.50mg',
    frequency: { morning: 1, midday: 0, evening: 1, every: 1, unit: 'days' },
    date_from: shiftDate(todayStr, -14),
    date_to: null,
    optional: false,
    meal_wait_minutes: null,
    created_at: '2026-01-01T00:00:00Z',
    updated_at: '2026-01-01T00:00:00Z',
  },
  {
    id: 'assign-2',
    medication_id: 'med-liquid-1',
    pet_id: mockPetId,
    formulation_id: 'form-2',
    formulation: mockMedFormulations[1],
    dose_fraction: null,
    liquid_dose_ml: null,
    effective_dose_mg: null,
    dose_label: 'As needed',
    frequency: { morning: 1, midday: 0, evening: 0, every: 1, unit: 'days' },
    date_from: shiftDate(todayStr, -6),
    date_to: null,
    optional: true,
    meal_wait_minutes: null,
    created_at: '2026-01-08T00:00:00Z',
    updated_at: '2026-01-08T00:00:00Z',
  },
  {
    id: 'assign-3',
    medication_id: 'med-pill-2',
    pet_id: mockPetId,
    formulation_id: 'form-3',
    formulation: mockMedFormulations[2]!,
    dose_fraction: 'whole',
    liquid_dose_ml: null,
    effective_dose_mg: 50,
    dose_label: '1 × 50mg = 50.00mg',
    frequency: { morning: 1, midday: 0, evening: 0, every: 1, unit: 'days' },
    date_from: shiftDate(todayStr, -10),
    date_to: null,
    optional: false,
    meal_wait_minutes: null,
    created_at: '2026-01-10T00:00:00Z',
    updated_at: '2026-01-10T00:00:00Z',
  },
];

export const mockDailyMedAssignments: DailyMedAssignment[] = [
  {
    medication: mockMedications[0]!,
    assignment: mockMedAssignments[0]!,
    intakes: [{
      id: 'intake-1',
      pet_id: mockPetId,
      medication_id: mockMedications[0]!.id,
      assignment_id: mockMedAssignments[0]!.id,
      assignment: mockMedAssignments[0]!,
      dose_fraction_override: null,
      liquid_dose_ml_override: null,
      effective_dose_fraction: 'half',
      effective_dose_mg: 2.5,
      dose_label: mockMedAssignments[0]!.dose_label,
      occurred_at: `${todayStr}T08:05:00Z`,
      local_date: todayStr,
      taken: true,
      note: null,
      source_type: 'manual',
      created_at: `${todayStr}T08:05:00Z`,
    }],
  },
  {
    medication: mockMedications[1]!,
    assignment: mockMedAssignments[1]!,
    intakes: [],
  },
];

export const mockBundleDailyAssignments: DailyMedAssignment[] = [
  {
    medication: mockMedications[0]!,
    assignment: mockMedAssignments[0]!,
    intakes: [],
  },
  {
    medication: mockMedications[2]!,
    assignment: mockMedAssignments[2]!,
    intakes: [],
  },
  // Non-bundle scheduled med so the "Meds" section always renders in bundle stories
  {
    medication: mockMedications[1]!,
    assignment: {
      ...mockMedAssignments[1]!,
      id: 'assign-2-scheduled',
      optional: false,
      liquid_dose_ml: 0.5,
      dose_label: '0.50ml',
      meal_wait_minutes: null,
    },
    intakes: [],
  },
];

export const mockMedBundles: MedBundle[] = [
  {
    id: 'bundle-1',
    pet_id: mockPetId,
    name: 'Prednisolone + Gabapentin',
    items: [
      { medication_id: 'med-pill-1', medication: mockMedications[0]! },
      { medication_id: 'med-pill-2', medication: mockMedications[2]! },
    ],
    created_at: '2026-01-12T00:00:00Z',
    updated_at: '2026-01-12T00:00:00Z',
  },
];

export function mockCkdStatus(): CkdStatus {
  const now = Date.now();
  const at = (minutes: number) => new Date(now - minutes * 60_000).toISOString();
  return {
    pet_id: mockPetId,
    as_of: at(0),
    warn_after_minutes: 180,
    max_interval_minutes: 240,
    liquid: { last_at: at(20), category: 'water', elapsed_minutes: 20, status: 'ok' },
    food: { last_at: at(250), category: 'wet_food', elapsed_minutes: 250, status: 'overdue' },
  };
}
