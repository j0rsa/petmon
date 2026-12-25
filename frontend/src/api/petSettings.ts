import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { api } from './client';

export type PetSettingsKey = 'med_nudge' | 'ckd_monitoring';

export interface NudgeSlot {
  enabled: boolean;
  /** Hour of day 0–23 by which the dose should have been logged. */
  deadline_hour: number;
}

export interface PetNudgeSchedule {
  morning: NudgeSlot;
  midday: NudgeSlot;
  evening: NudgeSlot;
}

export interface CkdMonitoringSettings {
  enabled: boolean;
}

export type PetSettingsMap = {
  med_nudge: PetNudgeSchedule;
  ckd_monitoring: CkdMonitoringSettings;
};

export const DEFAULT_NUDGE_SLOT: NudgeSlot = { enabled: false, deadline_hour: 9 };

export const DEFAULT_PET_NUDGE_SCHEDULE: PetNudgeSchedule = {
  morning: { enabled: false, deadline_hour: 9 },
  midday: { enabled: false, deadline_hour: 13 },
  evening: { enabled: false, deadline_hour: 20 },
};

export const PET_SETTINGS_DEFAULTS: PetSettingsMap = {
  med_nudge: DEFAULT_PET_NUDGE_SCHEDULE,
  ckd_monitoring: { enabled: false },
};

export const petSettingsApi = {
  get: <K extends PetSettingsKey>(petId: string, key: K) =>
    api.get<PetSettingsMap[K]>(`/pets/${petId}/settings/${key}`),
  update: <K extends PetSettingsKey>(petId: string, key: K, body: PetSettingsMap[K]) =>
    api.post<PetSettingsMap[K]>(`/pets/${petId}/settings/${key}`, body),
};

export function petSettingsQueryKey(petId: string, key: PetSettingsKey) {
  return ['pet-settings', petId, key] as const;
}

/**
 * Merge an API response over the defaults, one level into nested objects, so a
 * partial or empty response never causes `undefined` properties at render time.
 */
function mergeWithDefaults<T extends object>(data: unknown, defaults: T): T {
  if (!data || typeof data !== 'object') return defaults;
  const stored = data as Partial<T>;
  const merged = { ...defaults };
  for (const key of Object.keys(defaults) as (keyof T)[]) {
    const value = stored[key];
    if (value == null) continue;
    merged[key] = typeof value === 'object' ? { ...defaults[key], ...value } : value;
  }
  return merged;
}

export function usePetSettings<K extends PetSettingsKey>(petId: string | undefined, key: K) {
  const queryClient = useQueryClient();
  const queryKey = petId ? petSettingsQueryKey(petId, key) : (['pet-settings-disabled'] as const);

  const query = useQuery({
    queryKey,
    queryFn: () => petSettingsApi.get(petId!, key),
    enabled: Boolean(petId),
    // Shared between carers, so pick up someone else's change on the next visit.
    staleTime: 60_000,
  });

  const mutation = useMutation({
    mutationFn: (value: PetSettingsMap[K]) => petSettingsApi.update(petId!, key, value),
    onSuccess: (updated) => {
      queryClient.setQueryData(queryKey, updated);
    },
  });

  // Deep-merge with defaults so a partial/empty API response never crashes the UI.
  const settings = mergeWithDefaults(query.data, PET_SETTINGS_DEFAULTS[key]);

  return {
    settings,
    update: (value: PetSettingsMap[K]) => mutation.mutate(value),
    isLoading: query.isLoading,
    isSaving: mutation.isPending,
    error: mutation.error ?? query.error,
  };
}
