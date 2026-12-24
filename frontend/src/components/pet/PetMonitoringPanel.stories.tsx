import type { Meta, StoryObj } from '@storybook/react-vite';
import { expect, userEvent, waitFor, within } from 'storybook/test';
import { withPetMonitoring } from '../../stories/decorators';
import { mockPetId } from '../../stories/fixtures';
import { asNarrowStory } from '../../stories/viewport';
import { PetMonitoringPanel } from './PetMonitoringPanel';

const meta = {
  title: 'Pet/PetMonitoringPanel',
  component: PetMonitoringPanel,
  tags: ['autodocs'],
  parameters: { layout: 'padded' },
  args: { petId: mockPetId, canEdit: true },
} satisfies Meta<typeof PetMonitoringPanel>;

export default meta;
type Story = StoryObj<typeof meta>;

/** Answer the settings POST locally: echo the body, or fail. */
function stubSave(fail = false) {
  return () => {
    const original = window.fetch;
    window.fetch = async (input, init) => {
      const url = input instanceof Request ? input.url : String(input);
      if (!url.includes('/settings/ckd_monitoring')) return original(input, init);
      const body = fail ? JSON.stringify({ error: 'Save failed' }) : String(init?.body);
      return new Response(body, {
        status: fail ? 500 : 200,
        headers: { 'Content-Type': 'application/json' },
      });
    };
    return () => { window.fetch = original; };
  };
}

export const Enabled: Story = {
  decorators: [withPetMonitoring(true)],
  play: async ({ canvasElement }) => {
    await expect(within(canvasElement).getByLabelText('CKD Monitoring')).toBeChecked();
  },
};

/** Saves immediately, without a separate Save button. */
export const TogglesOn: Story = {
  decorators: [withPetMonitoring(false)],
  beforeEach: stubSave(),
  play: async ({ canvasElement }) => {
    const checkbox = within(canvasElement).getByLabelText('CKD Monitoring');
    await expect(checkbox).not.toBeChecked();
    await userEvent.click(checkbox);
    await waitFor(() => expect(checkbox).toBeChecked());
    await waitFor(() => expect(checkbox).toBeEnabled());
  },
};

/** Without profile permission the shared setting is visible but locked. */
export const ReadOnly: Story = {
  args: { canEdit: false },
  decorators: [withPetMonitoring(true)],
  play: async ({ canvasElement }) => {
    const checkbox = within(canvasElement).getByLabelText('CKD Monitoring');
    await expect(checkbox).toBeChecked();
    await expect(checkbox).toBeDisabled();
  },
};

export const SaveFailed: Story = {
  decorators: [withPetMonitoring(false)],
  beforeEach: stubSave(true),
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const checkbox = canvas.getByLabelText('CKD Monitoring');
    await userEvent.click(checkbox);
    await expect(await canvas.findByRole('alert')).toBeInTheDocument();
    await expect(checkbox).not.toBeChecked();
    await expect(checkbox).toBeEnabled();
  },
};

export const EnabledNarrow = asNarrowStory(Enabled);
export const TogglesOnNarrow = asNarrowStory(TogglesOn);
export const ReadOnlyNarrow = asNarrowStory(ReadOnly);
export const SaveFailedNarrow = asNarrowStory(SaveFailed);
