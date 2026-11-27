import React, { useCallback, useEffect, useState } from 'react';
import {
  AlertTriangle,
  CheckCircle2,
  FileSearch,
  RefreshCw,
  ShieldCheck,
} from 'lucide-react';
import { api } from '../../api';
import type { AuditLogEntry, AuditVerifyResult, User } from '../../types';
import { formatDateTime } from '../../utils/format';
import type { ToastKind } from '../Toast';

interface AuditLogTabProps {
  user: User;
  notify: (kind: ToastKind, msg: string) => void;
}

function shortHash(h: string): string {
  if (!h) return '—';
  if (h === 'GENESIS' || h.length <= 16) return h;
  return `${h.slice(0, 8)}…${h.slice(-6)}`;
}

export const AuditLogTab: React.FC<AuditLogTabProps> = ({ user, notify }) => {
  const [logs, setLogs] = useState<AuditLogEntry[]>([]);
  const [loading, setLoading] = useState(true);
  const [actionFilter, setActionFilter] = useState('');
  const [usernameFilter, setUsernameFilter] = useState('');
  const [verifying, setVerifying] = useState(false);
  const [verifyResult, setVerifyResult] = useState<AuditVerifyResult | null>(null);

  const loadLogs = useCallback(async () => {
    setLoading(true);
    try {
      const data = await api.getAuditLogs({
        action: actionFilter.trim() || undefined,
        username: usernameFilter.trim() || undefined,
        limit: 100,
      });
      setLogs(data);
    } catch (err) {
      notify('error', err instanceof Error ? err.message : 'Lỗi tải Audit Log');
    } finally {
      setLoading(false);
    }
  }, [actionFilter, notify, usernameFilter]);

  useEffect(() => {
    void loadLogs();
  }, [loadLogs]);

  const canVerify = !user.permissions || user.permissions.includes('audit.verify');

  const handleVerifyChain = async () => {
    setVerifying(true);
    try {
      const res = await api.verifyAuditLogs();
      setVerifyResult(res);
      notify(
        res.valid ? 'success' : 'error',
        res.valid
          ? `Chuỗi Hash SHA-256 toàn vẹn (${res.total_entries} bản ghi).`
          : `Phát hiện sai lệch chuỗi Audit Log tại ID #${res.broken_at_id ?? '?'}`
      );
    } catch (err) {
      notify('error', err instanceof Error ? err.message : 'Không thể xác minh chuỗi Audit Log');
    } finally {
      setVerifying(false);
    }
  };

  const handleFilterSubmit = (e: React.FormEvent) => {
    e.preventDefault();
    void loadLogs();
  };

  return (
    <div className="card">
      <div className="card-header">
        <div>
          <h2 className="card-title flex-row">
            <FileSearch size={18} color="#0f766e" />
            Nhật ký kiểm toán bất biến (Audit Log — SHA-256 Hash Chain)
          </h2>
          <div className="text-sm text-muted">
            Mỗi thao tác nghiệp vụ và quản trị đều được băm nối chuỗi SHA-256 chống sửa xóa dấu vết.
          </div>
        </div>

        <div className="flex-row">
          <button
            type="button"
            className="btn btn-secondary btn-sm"
            onClick={() => void loadLogs()}
            disabled={loading}
          >
            <RefreshCw size={14} /> Làm mới
          </button>
          <button
            type="button"
            className="btn btn-primary btn-sm"
            onClick={() => void handleVerifyChain()}
            disabled={verifying || !canVerify}
          >
            <ShieldCheck size={14} />
            {verifying ? 'Đang xác minh...' : 'Xác minh chuỗi Hash SHA-256'}
          </button>
        </div>
      </div>

      {verifyResult && (
        <div
          className={`alert ${verifyResult.valid ? 'alert-success' : 'alert-danger'} flex-between`}
        >
          <div className="flex-row">
            {verifyResult.valid ? <CheckCircle2 size={20} /> : <AlertTriangle size={20} />}
            <div>
              <strong>
                {verifyResult.valid
                  ? `CHUỖI HASH HỢP LỆ — Toàn vẹn ${verifyResult.total_entries} bản ghi`
                  : `PHÁT HIỆN CAN THIỆP DỮ LIỆU — Đứt gãy tại bản ghi #${verifyResult.broken_at_id ?? '?'}`}
              </strong>
              <div className="text-sm">{verifyResult.message}</div>
            </div>
          </div>
          <span className={`badge ${verifyResult.valid ? 'badge-success' : 'badge-danger'}`}>
            {verifyResult.valid ? 'VALID SHA-256' : 'TAMPERED'}
          </span>
        </div>
      )}

      <form onSubmit={handleFilterSubmit} className="flex-row" style={{ marginBottom: 14 }}>
        <input
          className="input"
          style={{ width: 220 }}
          placeholder="Lọc theo Action (vd: AUTH_LOGIN)..."
          value={actionFilter}
          onChange={(e) => setActionFilter(e.target.value)}
        />
        <input
          className="input"
          style={{ width: 200 }}
          placeholder="Lọc theo Username..."
          value={usernameFilter}
          onChange={(e) => setUsernameFilter(e.target.value)}
        />
        <button type="submit" className="btn btn-secondary btn-sm">
          Lọc nhật ký
        </button>
        {(actionFilter || usernameFilter) && (
          <button
            type="button"
            className="btn btn-ghost btn-sm"
            onClick={() => {
              setActionFilter('');
              setUsernameFilter('');
            }}
          >
            Xóa bộ lọc
          </button>
        )}
      </form>

      <div className="table-wrap">
        <table>
          <thead>
            <tr>
              <th>ID</th>
              <th>Thời gian</th>
              <th>Người thực hiện</th>
              <th>Hành động</th>
              <th>Đối tượng</th>
              <th>IP</th>
              <th>Chuỗi Hash (prev → entry)</th>
              <th>Chi tiết Payload</th>
            </tr>
          </thead>
          <tbody>
            {logs.map((entry) => (
              <tr key={entry.id}>
                <td className="mono fw-700">#{entry.id}</td>
                <td className="text-sm text-muted">{formatDateTime(entry.created_at)}</td>
                <td>
                  <div className="fw-600 mono">{entry.actor_username}</div>
                  {entry.actor_id !== null && (
                    <div className="text-xs text-muted">UID: {entry.actor_id}</div>
                  )}
                </td>
                <td>
                  <span className="badge badge-info mono">{entry.action}</span>
                </td>
                <td className="text-sm">
                  <span className="fw-600">{entry.target_type}</span>
                  {entry.target_id ? (
                    <span className="mono text-muted"> #{entry.target_id}</span>
                  ) : null}
                </td>
                <td className="mono text-xs text-muted">{entry.ip_address}</td>
                <td className="mono text-xs" title={`${entry.prev_hash} -> ${entry.entry_hash}`}>
                  <div className="text-muted">{shortHash(entry.prev_hash)}</div>
                  <div style={{ color: '#0f766e', fontWeight: 600 }}>
                    → {shortHash(entry.entry_hash)}
                  </div>
                </td>
                <td
                  className="mono text-xs text-muted"
                  style={{ maxWidth: 260, wordBreak: 'break-word' }}
                >
                  {entry.payload_json}
                </td>
              </tr>
            ))}
            {!loading && logs.length === 0 && (
              <tr>
                <td colSpan={8} className="text-muted" style={{ textAlign: 'center', padding: 20 }}>
                  Không có bản ghi nhật ký nào phù hợp.
                </td>
              </tr>
            )}
          </tbody>
        </table>
      </div>
    </div>
  );
};
