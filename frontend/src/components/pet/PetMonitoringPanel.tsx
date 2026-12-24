import { usePetSettings } from '../../api/petSettings';

export function PetMonitoringPanel({ petId, canEdit }: { petId: string; canEdit: boolean }) {
  const { settings, update, isLoading, isSaving, error } = usePetSettings(petId, 'ckd_monitoring');

  return (
    <section className="panel">
      <div>
        <p className="eyebrow">Health</p>
        <h3>Monitoring</h3>
      </div>
      <label className="checkbox-row" htmlFor="pet-ckd-monitoring">
        <input
          id="pet-ckd-monitoring"
          type="checkbox"
          aria-describedby="pet-ckd-monitoring-hint"
          checked={settings.enabled}
          disabled={!canEdit || isLoading || isSaving}
          onChange={(event) => update({ enabled: event.target.checked })}
        />
        CKD Monitoring
      </label>
      <p id="pet-ckd-monitoring-hint" className="muted-text" style={{ fontSize: '0.85rem' }}>
        Shows the time since the last drink and meal on Overview, with a 4-hour limit.
        Shown to everyone who cares for this pet.
      </p>
      {error && (
        <p role="alert" style={{ color: 'var(--error-text)', fontSize: '0.88rem' }}>
          {error instanceof Error ? error.message : 'Failed to load or save this setting.'}
        </p>
      )}
    </section>
  );
}
