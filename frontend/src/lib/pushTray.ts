import { notificationsApi } from '../api/notifications';

/** Largest page the API returns; a full page may hide further unread items. */
const UNREAD_PAGE_SIZE = 200;

/**
 * Close pushes on this device that were already read (or removed) elsewhere.
 * Runs only while the app is open: a silent push that closes them remotely
 * would make Safari revoke the subscription.
 */
export async function closeReadPushes(): Promise<void> {
  if (typeof navigator === 'undefined' || !('serviceWorker' in navigator)) return;
  try {
    const registration = await navigator.serviceWorker.getRegistration();
    if (!registration?.getNotifications) return;
    // Snapshot the tray first, so a push arriving during the request is kept.
    const shown = (await registration.getNotifications()).filter((item) => item.data?.notificationId);
    if (shown.length === 0) return;
    const unread = await notificationsApi.list({ unread_only: true, limit: UNREAD_PAGE_SIZE });
    if (unread.length >= UNREAD_PAGE_SIZE) return;
    const unreadIds = new Set(unread.map((item) => item.id));
    for (const item of shown) {
      if (!unreadIds.has(item.data.notificationId)) item.close();
    }
  } catch {
    // Best effort: the tray is tidied again on the next refresh.
  }
}
