import React from 'react';
import { AlertTriangle, CheckCircle2, Info, X, XCircle } from 'lucide-react';

export type ToastKind = 'success' | 'warning' | 'error' | 'info';

export interface ToastItem {
  id: string;
  kind: ToastKind;
  message: string;
}

interface ToastStackProps {
  toasts: ToastItem[];
  onDismiss: (id: string) => void;
}

export const ToastStack: React.FC<ToastStackProps> = ({ toasts, onDismiss }) => {
  if (toasts.length === 0) return null;

  return (
    <div className="toast-stack" role="status" aria-live="polite">
      {toasts.map((t) => (
        <div key={t.id} className={`toast ${t.kind}`}>
          <div className="flex-row" style={{ alignItems: 'flex-start', flexWrap: 'nowrap' }}>
            {t.kind === 'success' && <CheckCircle2 size={18} color="#15803d" style={{ flexShrink: 0, marginTop: 1 }} />}
            {t.kind === 'warning' && <AlertTriangle size={18} color="#d97706" style={{ flexShrink: 0, marginTop: 1 }} />}
            {t.kind === 'error' && <XCircle size={18} color="#b91c1c" style={{ flexShrink: 0, marginTop: 1 }} />}
            {t.kind === 'info' && <Info size={18} color="#1d4ed8" style={{ flexShrink: 0, marginTop: 1 }} />}
            <div style={{ wordBreak: 'break-word' }}>{t.message}</div>
          </div>
          <button
            type="button"
            className="btn btn-ghost btn-sm"
            style={{ padding: 2 }}
            onClick={() => onDismiss(t.id)}
            aria-label="Đóng thông báo"
          >
            <X size={15} />
          </button>
        </div>
      ))}
    </div>
  );
};
