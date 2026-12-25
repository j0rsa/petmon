import { useQuery } from '@tanstack/react-query';
import type { Category } from '../types';
import { api } from './client';

export type CkdIntakeStatus = 'ok' | 'soon' | 'overdue';

export interface CkdIntake {
  /** Null, like `category` and `elapsed_minutes`, when nothing was ever recorded. */
  last_at: string | null;
  category: Category | null;
  elapsed_minutes: number | null;
  status: CkdIntakeStatus;
}

export interface CkdStatus {
  pet_id: string;
  as_of: string;
  warn_after_minutes: number;
  max_interval_minutes: number;
  liquid: CkdIntake;
  food: CkdIntake;
}

export function ckdStatusQueryKey(petId: string) {
  return ['ckd-status', petId] as const;
}

/** The server owns the status, so poll it and catch up when the app is reopened. */
export function useCkdStatus(petId: string) {
  return useQuery({
    queryKey: ckdStatusQueryKey(petId),
    queryFn: () => api.get<CkdStatus>(`/nutrition/ckd?pet_id=${petId}`),
    staleTime: 30_000,
    refetchInterval: 60_000,
    refetchOnWindowFocus: true,
  });
}
