import { useEffect } from 'react';
import { useQueryClient } from '@tanstack/react-query';
import { useLocation, useNavigate } from 'react-router-dom';
import { notificationsApi } from '../api/notifications';
import { OPENED_NOTIFICATION_PARAM } from '../lib/openedNotification';
import { closeReadPushes } from '../lib/pushTray';
import { NOTIFICATIONS_QUERY_KEY, UNREAD_COUNT_QUERY_KEY, useNotificationUnreadCount } from './useNotifications';

/** Marks a tapped push as read and keeps this device's tray in step with the inbox. */
export function usePushTray() {
  const queryClient = useQueryClient();
  const navigate = useNavigate();
  const { pathname, search, hash } = useLocation();
  const { dataUpdatedAt } = useNotificationUnreadCount();

  // The count refreshes on open, on focus and after every read.
  useEffect(() => {
    if (dataUpdatedAt) void closeReadPushes();
  }, [dataUpdatedAt]);

  useEffect(() => {
    const params = new URLSearchParams(search);
    const id = params.get(OPENED_NOTIFICATION_PARAM);
    if (!id) return;
    params.delete(OPENED_NOTIFICATION_PARAM);
    navigate({ pathname, search: params.toString(), hash }, { replace: true });
    notificationsApi
      .markRead(id)
      // Already pruned or read-only session: opening the page still worked.
      .catch(() => {})
      .finally(() => {
        void queryClient.invalidateQueries({ queryKey: NOTIFICATIONS_QUERY_KEY });
        void queryClient.invalidateQueries({ queryKey: UNREAD_COUNT_QUERY_KEY });
      });
  }, [hash, navigate, pathname, queryClient, search]);
}
