// Imported by the service worker: keep this file free of app dependencies.

/** Query parameter naming the notification whose push opened the app. */
export const OPENED_NOTIFICATION_PARAM = 'notification';

/** App-relative URL that tells the app which push was tapped. */
export function openedNotificationUrl(url: string, notificationId: string | undefined, origin: string): string {
  if (!notificationId) return url;
  const target = new URL(url, origin);
  target.searchParams.set(OPENED_NOTIFICATION_PARAM, notificationId);
  return `${target.pathname}${target.search}${target.hash}`;
}
