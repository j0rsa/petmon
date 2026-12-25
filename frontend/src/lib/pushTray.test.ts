import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { notificationsApi, type NotificationItem } from '../api/notifications';
import { openedNotificationUrl } from './openedNotification';
import { closeReadPushes } from './pushTray';

vi.mock('../api/notifications', () => ({ notificationsApi: { list: vi.fn() } }));

const origin = 'https://pets.example.test';

describe('openedNotificationUrl', () => {
  it('adds the id and keeps the query and hash', () => {
    expect(openedNotificationUrl('/elimination/2026-01-02#record-1', 'n1', origin))
      .toBe('/elimination/2026-01-02?notification=n1#record-1');
    expect(openedNotificationUrl('/x?a=1', 'n1', origin)).toBe('/x?a=1&notification=n1');
  });

  it('leaves pushes without an id alone', () => {
    expect(openedNotificationUrl('/settings', undefined, origin)).toBe('/settings');
  });
});

describe('closeReadPushes', () => {
  const push = (notificationId?: string) => ({ data: { notificationId }, close: vi.fn() });
  const unread = (...ids: string[]) => ids.map((id) => ({ id }) as NotificationItem);

  function showTray(items: ReturnType<typeof push>[]) {
    vi.stubGlobal('navigator', {
      serviceWorker: { getRegistration: async () => ({ getNotifications: async () => items }) },
    });
  }

  beforeEach(() => vi.mocked(notificationsApi.list).mockReset());
  afterEach(() => vi.unstubAllGlobals());

  it('closes only pushes that are no longer unread', async () => {
    const [read, stillUnread, withoutId] = [push('read'), push('unread'), push()];
    showTray([read, stillUnread, withoutId]);
    vi.mocked(notificationsApi.list).mockResolvedValue(unread('unread'));
    await closeReadPushes();
    expect(read.close).toHaveBeenCalledOnce();
    expect(stillUnread.close).not.toHaveBeenCalled();
    expect(withoutId.close).not.toHaveBeenCalled();
  });

  it('skips the request when the tray is empty', async () => {
    showTray([]);
    await closeReadPushes();
    expect(notificationsApi.list).not.toHaveBeenCalled();
  });

  it('keeps everything when the unread list is unavailable or truncated', async () => {
    const shown = push('n1');
    showTray([shown]);
    vi.mocked(notificationsApi.list).mockRejectedValueOnce(new Error('offline'));
    await closeReadPushes();
    vi.mocked(notificationsApi.list).mockResolvedValueOnce(unread(...Array.from({ length: 200 }, (_, i) => `u${i}`)));
    await closeReadPushes();
    expect(shown.close).not.toHaveBeenCalled();
  });
});
