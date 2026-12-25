import type { Meta, StoryObj } from '@storybook/react-vite';
import { expect, fn, userEvent, within } from 'storybook/test';
import { mockNutritionRecords, mockPetId } from '../stories/fixtures';
import { NutritionRecordRow } from './NutritionDayPanel';
import { ApplicationExtensionsProvider } from '../context/ApplicationExtensions';

const noop = () => undefined;

const timezonePolicy = {
  sessionKey: 'record-timezone',
  timezone: 'Asia/Tokyo',
  permissions: async () => ({ view: false, writeRecords: false, writeProfile: false, manageIntegrations: false, create: false, delete: false, changeStatus: false }),
};

const editingRecord = {
  id: 'rec-edit',
  pet_id: mockPetId,
  occurred_at: '2024-06-15T09:21:00Z',
  local_date: '2024-06-15',
  category: 'liquids',
  amount: 10,
  unit: 'ml',
  note: 'Katovit mit Ente, col',
  source_type: 'manual',
  created_at: '2024-06-15T09:21:00Z',
  updated_at: '2024-06-15T09:21:00Z',
};

const meta = {
  title: 'Nutrition/NutritionRecordRow',
  component: NutritionRecordRow,
  tags: ['autodocs'],
  parameters: { layout: 'padded' },
  decorators: [
    (Story) => (
      <div className="panel" style={{ maxWidth: 640 }}>
        <div className="entry-rows">
          <Story />
        </div>
      </div>
    ),
  ],
  args: {
    record: mockNutritionRecords[0],
    viewDate: '2024-06-15',
    onSave: fn(),
    onDelete: noop,
    saving: false,
    savingPaused: false,
    deleting: false,
    deletingPaused: false,
    canWrite: true,
  },
} satisfies Meta<typeof NutritionRecordRow>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Display: Story = {};

export const DisplayWithNote: Story = {
  args: {
    record: mockNutritionRecords[1],
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const note = canvas.getByText('chicken pate');
    await expect(note.closest('.entry-row')).not.toBeNull();
    await expect(note).toHaveClass('entry-record-note');
  },
};

export const DisplayWithLongNote: Story = {
  args: {
    record: {
      ...mockNutritionRecords[1],
      note: 'Katovit mit Ente, col — leftover from the evening bowl plus a little extra gravy',
    },
  },
  parameters: {
    docs: {
      description: {
        story: 'Long notes stay on the same row as category and amount, truncating with an ellipsis.',
      },
    },
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const note = canvas.getByText(/Katovit mit Ente/);
    await expect(note.closest('.entry-row')).not.toBeNull();
  },
};

export const Editing: Story = {
  args: {
    record: editingRecord,
    defaultEditing: true,
  },
  parameters: {
    docs: {
      description: {
        story:
          'Edit time, category, amount, and note. Move-day actions use compact captions ⬅️🗓️ / ➡️🗓️ (full “Move to yesterday/tomorrow” remains the accessible name).',
      },
    },
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const yesterday = canvas.getByRole('button', { name: 'Move to yesterday' });
    const tomorrow = canvas.getByRole('button', { name: 'Move to tomorrow' });
    await expect(yesterday).toHaveTextContent('⬅️🗓️');
    await expect(tomorrow).toHaveTextContent('➡️🗓️');
  },
};

export const EditingSavingMoveDate: Story = {
  args: {
    record: editingRecord,
    defaultEditing: true,
    saving: true,
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(canvas.getByRole('button', { name: 'Move to yesterday' })).toBeDisabled();
    await expect(canvas.getByRole('button', { name: 'Move to tomorrow' })).toBeDisabled();
    await expect(canvas.getByRole('button', { name: 'Move to yesterday' })).toHaveTextContent('⬅️🗓️');
    await expect(canvas.getByRole('button', { name: 'Move to tomorrow' })).toHaveTextContent('➡️🗓️');
  },
};

export const EditingSavingPausedMoveDate: Story = {
  args: {
    record: editingRecord,
    defaultEditing: true,
    saving: true,
    savingPaused: true,
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(canvas.getByRole('button', { name: 'Move to yesterday' })).toHaveAttribute(
      'title',
      'Offline…',
    );
    await expect(canvas.getByRole('button', { name: 'Move to tomorrow' })).toHaveAttribute(
      'title',
      'Offline…',
    );
    await expect(canvas.getByRole('button', { name: 'Move to yesterday' })).toHaveTextContent('⬅️🗓️');
  },
};

/** Mobile width: compact ⬅️🗓️ / ➡️🗓️ captions keep the edit action row usable. */
export const EditingNarrow: Story = {
  ...Editing,
  globals: { viewport: { value: 'galaxyZFoldCover' } },
  parameters: {
    ...Editing.parameters,
    docs: {
      description: {
        story:
          'Mobile edit form: move-day buttons stay compact (⬅️🗓️ / ➡️🗓️) instead of wrapping long “Move to yesterday/tomorrow” labels.',
      },
    },
  },
  decorators: [
    (Story) => (
      <div className="panel" style={{ maxWidth: 354 }}>
        <div className="entry-rows">
          <Story />
        </div>
      </div>
    ),
  ],
};

export const MoveToYesterday: Story = {
  args: {
    record: editingRecord,
    defaultEditing: true,
    onSave: fn(),
  },
  play: async ({ canvasElement, args }) => {
    const canvas = within(canvasElement);
    await userEvent.click(canvas.getByRole('button', { name: 'Move to yesterday' }));
    await expect(args.onSave).toHaveBeenCalledWith('rec-edit', {
      occurred_at: '2024-06-15T09:21:00Z',
      local_date: '2024-06-14',
      category: 'liquids',
      amount: 10,
      unit: 'ml',
      note: 'Katovit mit Ente, col',
    });
  },
};

export const InstantAndJournalDateStayIndependent: Story = {
  args: {
    record: { ...editingRecord, occurred_at: '2026-01-01T00:30:00.123456789Z', local_date: '2026-01-03' },
    onSave: fn(),
  },
  decorators: [(Story) => <ApplicationExtensionsProvider value={timezonePolicy}><Story /></ApplicationExtensionsProvider>],
  play: async ({ canvasElement, args }) => {
    const canvas = within(canvasElement);
    await expect(canvas.getByText('09:30')).toBeInTheDocument();
    await userEvent.click(canvas.getByRole('button', { name: 'Edit' }));
    await expect(canvas.getByLabelText('Time')).toHaveValue('09:30');
    await userEvent.click(canvas.getByRole('button', { name: 'Save' }));
    await expect(args.onSave).toHaveBeenCalledWith('rec-edit', expect.objectContaining({
      occurred_at: '2026-01-01T00:30:00.123456789Z', local_date: '2026-01-03',
    }));
  },
};

export const MoveToTomorrow: Story = {
  args: {
    record: editingRecord,
    defaultEditing: true,
    onSave: fn(),
  },
  play: async ({ canvasElement, args }) => {
    const canvas = within(canvasElement);
    await userEvent.click(canvas.getByRole('button', { name: 'Move to tomorrow' }));
    await expect(args.onSave).toHaveBeenCalledWith('rec-edit', {
      occurred_at: '2024-06-15T09:21:00Z',
      local_date: '2024-06-16',
      category: 'liquids',
      amount: 10,
      unit: 'ml',
      note: 'Katovit mit Ente, col',
    });
  },
};

export const MoveToYesterdayKeepsEditedTimeAndNote: Story = {
  args: {
    record: editingRecord,
    defaultEditing: true,
    onSave: fn(),
  },
  play: async ({ canvasElement, args }) => {
    const canvas = within(canvasElement);
    await userEvent.clear(canvas.getByLabelText('Time'));
    await userEvent.type(canvas.getByLabelText('Time'), '14:05');
    await userEvent.clear(canvas.getByLabelText('Note'));
    await userEvent.type(canvas.getByLabelText('Note'), 'Evening top-up');
    await userEvent.click(canvas.getByRole('button', { name: 'Move to yesterday' }));
    await expect(args.onSave).toHaveBeenCalledWith('rec-edit', {
      occurred_at: '2024-06-15T14:05:00.000Z',
      local_date: '2024-06-14',
      category: 'liquids',
      amount: 10,
      unit: 'ml',
      note: 'Evening top-up',
    });
  },
};

export const EditingWithDisplayBelow: Story = {
  render: (args) => (
    <>
      <NutritionRecordRow {...args} />
      <NutritionRecordRow
        record={{
          id: 'rec-below',
          pet_id: mockPetId,
          occurred_at: '2024-06-15T07:39:00Z',
          local_date: '2024-06-15',
          category: 'wet_food',
          amount: 13,
          unit: 'g',
          source_type: 'manual',
          created_at: '2024-06-15T07:39:00Z',
          updated_at: '2024-06-15T07:39:00Z',
        }}
        viewDate="2024-06-15"
        onSave={noop}
        onDelete={noop}
        saving={false}
        savingPaused={false}
        deleting={false}
        deletingPaused={false}
        canWrite
      />
    </>
  ),
  args: Editing.args,
};
