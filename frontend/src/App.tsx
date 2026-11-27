import React, { useCallback, useEffect, useState } from 'react';
import { api, getStoredToken, setStoredToken } from './api';
import { BackofficeLayout } from './components/backoffice/BackofficeLayout';
import { InternetBankingPortal } from './components/ibanking/InternetBankingPortal';
import { LoginView } from './components/LoginView';
import { ToastStack, type ToastItem, type ToastKind } from './components/Toast';
import type { LoginResponse, User } from './types';

export const App: React.FC = () => {
  const [user, setUser] = useState<User | null>(null);
  const [booting, setBooting] = useState(true);
  const [toasts, setToasts] = useState<ToastItem[]>([]);

  const notify = useCallback((kind: ToastKind, message: string) => {
    const id = `${Date.now()}-${Math.random().toString(36).slice(2, 7)}`;
    setToasts((prev) => [...prev.slice(-4), { id, kind, message }]);
    setTimeout(() => {
      setToasts((prev) => prev.filter((t) => t.id !== id));
    }, 6000);
  }, []);

  const dismissToast = useCallback((id: string) => {
    setToasts((prev) => prev.filter((t) => t.id !== id));
  }, []);

  useEffect(() => {
    const token = getStoredToken();
    if (!token) {
      setBooting(false);
      return;
    }
    api
      .me()
      .then((me) => setUser(me))
      .catch(() => {
        setStoredToken(null);
        setUser(null);
      })
      .finally(() => setBooting(false));
  }, []);

  const handleLoginSuccess = (res: LoginResponse) => {
    setStoredToken(res.token);
    setUser(res.user);
    notify('success', `Chào mừng ${res.user.full_name} đã đăng nhập thành công!`);
  };

  const handleLogout = async () => {
    try {
      await api.logout();
    } catch {
      // ignore logout error if token expired
    }
    setStoredToken(null);
    setUser(null);
    notify('info', 'Bạn đã đăng xuất khỏi hệ thống.');
  };

  if (booting) {
    return (
      <div
        style={{
          minHeight: '100vh',
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'center',
          color: '#475569',
        }}
      >
        Đang khởi tạo phiên làm việc Core Banking...
      </div>
    );
  }

  return (
    <>
      <ToastStack toasts={toasts} onDismiss={dismissToast} />
      {!user ? (
        <LoginView onSuccess={handleLoginSuccess} />
      ) : user.role === 'CUSTOMER' ? (
        <InternetBankingPortal user={user} onLogout={() => void handleLogout()} notify={notify} />
      ) : (
        <BackofficeLayout user={user} onLogout={() => void handleLogout()} notify={notify} />
      )}
    </>
  );
};

export default App;
