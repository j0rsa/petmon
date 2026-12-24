import { useCkdStatus, type CkdIntake, type CkdIntakeStatus } from '../api/ckd';
import { usePetSettings } from '../api/petSettings';
import { useFormatDate, useFormatTime } from '../context/useDisplaySettings';
import { useTime } from '../context/useTime';
import { shiftDate } from '../lib/dates';
import { formatElapsedMinutes } from '../lib/elapsed';
import { CATEGORY_LABELS } from '../types';

const STATUS_LABELS: Record<CkdIntakeStatus, string> = {
  ok: 'On time',
  soon: 'Due soon',
  overdue: 'Overdue',
};

function IntakeCard({ label, intake, stale }: { label: string; intake: CkdIntake; stale: boolean }) {
  const { today, toCivil } = useTime();
  const formatTime = useFormatTime();
  const formatDate = useFormatDate();
  const { last_at: lastAt, category, elapsed_minutes: elapsed, status } = intake;

  let day = '';
  if (lastAt) {
    const date = toCivil(lastAt).slice(0, 10);
    if (date === shiftDate(today, -1)) day = 'Yesterday';
    else if (date !== today) day = formatDate(date, 'short');
  }

  return (
    <div className="ckd-intake" role="group" aria-label={label} data-status={stale ? undefined : status}>
      <span className="metric-label">{label}</span>
      <strong className="ckd-intake-time">{lastAt ? formatTime(lastAt) : '—'}</strong>
      <span className="ckd-intake-detail">
        {lastAt
          ? [
              day,
              // Elapsed time stops being true once refreshes fail.
              !stale && elapsed != null ? `${formatElapsedMinutes(elapsed)} ago` : '',
              category ? CATEGORY_LABELS[category] : '',
            ].filter(Boolean).join(' · ')
          : 'No records yet'}
      </span>
      {!stale && <span className="ckd-intake-status">{STATUS_LABELS[status]}</span>}
    </div>
  );
}

function CkdPanel({ petId }: { petId: string }) {
  const { data, isError, fetchStatus } = useCkdStatus(petId);
  // Offline queries pause instead of failing.
  const stale = isError || fetchStatus === 'paused';

  return (
    <section className="panel">
      <div>
        <p className="eyebrow">CKD monitoring</p>
        <h3>Last drink and meal</h3>
      </div>
      {data ? (
        <div className="ckd-intakes">
          <IntakeCard label="Last drink" intake={data.liquid} stale={stale} />
          <IntakeCard label="Last meal" intake={data.food} stale={stale} />
        </div>
      ) : !stale && <p className="muted-text">Loading…</p>}
      {stale && (
        <p role="alert" style={{ color: 'var(--error-text)', fontSize: '0.88rem' }}>
          Couldn&apos;t update. Check your connection.
        </p>
      )}
    </section>
  );
}

/** Overview widget; renders nothing unless CKD Monitoring is on for the pet. */
export function CkdWidget({ petId }: { petId: string }) {
  const { settings } = usePetSettings(petId, 'ckd_monitoring');
  return settings.enabled ? <CkdPanel petId={petId} /> : null;
}
