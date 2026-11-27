import React, { useCallback, useEffect, useRef, useState } from 'react';
import { Bell, CheckCheck } from 'lucide-react';
import { api, getStoredToken } from '../api';
import type { NotificationItem } from '../types';
import { formatDateTime } from '../utils/format';
import type { ToastKind } from './Toast';

interface NotificationBellProps {
  notify: (kind: ToastKind, msg: string) => void;
}

function isReadFlag(val: boolean | number): boolean {
  return val === true || val === 1;
}

export const NotificationBell: React.FC<NotificationBellProps> = ({ notify }) => {
  const [items, setItems] = useState<NotificationItem[]>([]);
  const [open, setOpen] = useState(false);
  const wrapRef = useRef<HTMLDivElement | null>(null);

  const loadNotifications = useCallback(async () => {
    try {
      const list = await api.getNotifications();
      setItems(list);
    } catch {
      // silent if notifications unavailable
    }
  }, []);

  useEffect(() => {
    void loadNotifications();
  }, [loadNotifications]);

  // WebSocket realtime connection
  useEffect(() => {
    const token = getStoredToken();
    if (!token) return;

    let cancelled = false;
    let ws: WebSocket | null = null;
    let reconnectTimer: ReturnType<typeof setTimeout> | null = null;

    const connect = () => {
      if (cancelled) return;
      const proto = window.location.protocol === 'https:' ? 'wss:' : 'ws:';
      const url = `${proto}//${window.location.host}/api/ws/notifications?token=${encodeURIComponent(token)}`;
      try {
        ws = new WebSocket(url);
      } catch {
        return;
      }

      ws.onmessage = (ev) => {
        try {
          const parsed = JSON.parse(ev.data) as Partial<NotificationItem>;
          const newItem: NotificationItem = {
            id: typeof parsed.id === 'number' ? parsed.id : Date.now(),
            user_id: typeof parsed.user_id === 'number' ? parsed.user_id : 0,
            title: parsed.title ?? 'Thông báo hệ thống',
            message: parsed.message ?? '',
            is_read: parsed.is_read ?? false,
            created_at: parsed.created_at ?? new Date().toISOString(),
          };
          setItems((prev) => {
            if (prev.some((x) => x.id === newItem.id && newItem.id > 0)) {
              return prev;
            }
            return [newItem, ...prev].slice(0, 50);
          });
          notify('info', `${newItem.title}: ${newItem.message}`);
        } catch {
          // ignore malformed ws frame
        }
      };

      ws.onclose = () => {
        if (!cancelled) {
          reconnectTimer = setTimeout(connect, 3500);
        }
      };

      ws.onerror = () => {
        // onclose will handle cleanup/reconnect silently
      };
    };

    connect();

    return () => {
      cancelled = true;
      if (reconnectTimer) clearTimeout(reconnectTimer);
      if (ws && (ws.readyState === WebSocket.OPEN || ws.readyState === WebSocket.CONNECTING)) {
        ws.close();
      }
    };
  }, [notify]);

  // Close dropdown on outside click
  useEffect(() => {
    const handleClick = (e: MouseEvent) => {
      if (wrapRef.current && !wrapRef.current.contains(e.target as Node)) {
        setOpen(false);
      }
    };
    document.addEventListener('mousedown', handleClick);
    return () => document.removeEventListener('mousedown', handleClick);
  }, []);

  const unreadCount = items.filter((n) => !isReadFlag(n.is_read)).length;

  const handleMarkOneRead = async (item: NotificationItem) => {
    if (isReadFlag(item.is_read)) return;
    try {
      await api.markNotificationRead(item.id);
      setItems((prev) =>
        prev.map((n) => (n.id === item.id ? { ...n, is_read: true } : n))
      );
    } catch {
      // ignore
    }
  };

  const handleMarkAllRead = async () => {
    try {
      await api.markAllNotificationsRead();
      setItems((prev) => prev.map((n) => ({ ...n, is_read: true })));
    } catch (err) {
      notify('error', err instanceof Error ? err.message : 'Không thể đánh dấu đã đọc');
    }
  };

  return (
    <div className="notif-bell-wrap" ref={wrapRef}>
      <button
        type="button"
        className="btn btn-secondary btn-sm notif-bell-btn"
        onClick={() => {
          setOpen((v) => !v);
          if (!open) void loadNotifications();
        }}
        aria-label="Thông báo realtime"
      >
        <Bell size={15} />
        <span>Thông báo</span>
        {unreadCount > 0 && <span className="notif-badge">{unreadCount}</span>}
      </button>

      {open && (
        <div className="notif-dropdown">
          <div className="notif-dropdown-header">
            <strong>Thông báo ({unreadCount} chưa đọc)</strong>
            {unreadCount > 0 && (
              <button
                type="button"
                className="btn btn-ghost btn-sm"
                onClick={() => void handleMarkAllRead()}
              >
                <CheckCheck size={14} /> Đánh dấu tất cả đã đọc
              </button>
            )}
          </div>

          <div className="notif-list">
            {items.length === 0 ? (
              <div className="text-muted text-sm" style={{ padding: 18, textAlign: 'center' }}>
                Chưa có thông báo nào.
              </div>
            ) : (
              items.map((n) => {
                const read = isReadFlag(n.is_read);
                return (
                  <button
                    key={n.id}
                    type="button"
                    className={`notif-item ${read ? 'read' : 'unread'}`}
                    onClick={() => void handleMarkOneRead(n)}
                  >
                    <div className="flex-between" style={{ width: '100%', gap: 6 }}>
                      <strong style={{ fontSize: 13 }}>{n.title}</strong>
                      {!read && <span className="notif-dot" />}
                    </div>
                    <div className="text-xs" style={{ color: '#334155', textAlign: 'left' }}>
                      {n.message}
                    </div>
                    <div className="text-xs text-muted">{formatDateTime(n.created_at)}</div>
                  </button>
                );
              })
            )}
          </div>
        </div>
      )}
    </div>
  );
};
