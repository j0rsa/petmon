import type { Meta, StoryObj } from '@storybook/react-vite';
import { expect, within } from 'storybook/test';
import type { CkdIntake } from '../api/ckd';
import { withCkdStatus } from '../stories/decorators';
import { mockPetId } from '../stories/fixtures';
import { asNarrowStory } from '../stories/viewport';
import { CkdWidget } from './CkdWidget';

const meta = {
  title: 'Components/CkdWidget',
  component: CkdWidget,
  tags: ['autodocs'],
  parameters: { layout: 'padded' },
  args: { petId: mockPetId },
} satisfies Meta<typeof CkdWidget>;

export default meta;
type Story = StoryObj<typeof meta>;

function intake(minutes: number, category: CkdIntake['category'], status: CkdIntake['status']): CkdIntake {
  return {
    last_at: new Date(Date.now() - minutes * 60_000).toISOString(),
    category,
    elapsed_minutes: minutes,
    status,
  };
}

const never: CkdIntake = { last_at: null, category: null, elapsed_minutes: null, status: 'overdue' };

export const OnTimeAndDueSoon: Story = {
  decorators: [withCkdStatus({ liquid: intake(20, 'water', 'ok'), food: intake(185, 'wet_food', 'soon') })],
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const drink = canvas.getByRole('group', { name: 'Last drink' });
    const meal = canvas.getByRole('group', { name: 'Last meal' });
    await expect(within(drink).getByText('On time')).toBeInTheDocument();
    await expect(within(drink).getByText(/20m ago · Water/)).toBeInTheDocument();
    await expect(within(meal).getByText('Due soon')).toBeInTheDocument();
    await expect(within(meal).getByText(/3h 5m ago/)).toBeInTheDocument();
    const color = (el: HTMLElement) => getComputedStyle(el.querySelector('strong')!).color;
    await expect(color(drink)).not.toBe(color(meal));
  },
};

/** The previous day's intake still counts after midnight. */
export const OverdueFromYesterday: Story = {
  decorators: [withCkdStatus({ liquid: intake(1440, 'liquids', 'overdue'), food: intake(1440, 'dry_food', 'overdue') })],
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(canvas.getAllByText('Overdue')).toHaveLength(2);
    await expect(canvas.getAllByText(/Yesterday · 1d ago/)).toHaveLength(2);
  },
};

export const NeverRecorded: Story = {
  decorators: [withCkdStatus({ liquid: never, food: never })],
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(canvas.getAllByText('No records yet')).toHaveLength(2);
    await expect(canvas.getAllByText('Overdue')).toHaveLength(2);
  },
};

/** A failed refresh keeps the last times but drops colour, status and elapsed time. */
export const RefreshFailed: Story = {
  decorators: [withCkdStatus({ liquid: intake(20, 'water', 'ok'), food: intake(30, 'dry_food', 'ok') }, { failed: true })],
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(canvas.getByRole('alert')).toHaveTextContent("Couldn't update");
    await expect(canvas.getByRole('group', { name: 'Last drink' })).toBeInTheDocument();
    await expect(canvas.queryByText('On time')).not.toBeInTheDocument();
    await expect(canvas.queryByText(/ago/)).not.toBeInTheDocument();
  },
};

export const Disabled: Story = {
  decorators: [withCkdStatus({ liquid: never, food: never }, { enabled: false })],
  play: async ({ canvasElement }) => {
    await expect(within(canvasElement).queryByText('CKD monitoring')).not.toBeInTheDocument();
  },
};

export const OnTimeAndDueSoonNarrow = asNarrowStory(OnTimeAndDueSoon);
export const OverdueFromYesterdayNarrow = asNarrowStory(OverdueFromYesterday);
export const NeverRecordedNarrow = asNarrowStory(NeverRecorded);
export const RefreshFailedNarrow = asNarrowStory(RefreshFailed);
export const DisabledNarrow = asNarrowStory(Disabled);
