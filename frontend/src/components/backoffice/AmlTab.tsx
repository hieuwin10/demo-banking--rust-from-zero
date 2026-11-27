import React, { useCallback, useEffect, useState } from 'react';
import {
  AlertOctagon,
  Ban,
  CheckCircle2,
  Plus,
  RefreshCw,
  ShieldAlert,
  Trash2,
  XCircle,
} from 'lucide-react';
import { api } from '../../api';
import type { AmlAlert, BlacklistEntry, User } from '../../types';
import { formatDateTime, formatVND, statusBadgeClass } from '../../utils/format';
import { Modal } from '../Modal';
import type { ToastKind } from '../Toast';

interface AmlTabProps {
  user: User;
  notify: (kind: ToastKind, msg: string) => void;
}

export const AmlTab: React.FC<AmlTabProps> = ({ user, notify }) => {
  const [alerts, setAlerts] = useState<AmlAlert[]>([]);
  const [blacklist, setBlacklist] = useState<BlacklistEntry[]>([]);
  const [statusFilter, setStatusFilter] = useState<string>('');
  const [loading, setLoading] = useState(true);

  // Blacklist form
  const [entryType, setEntryType] = useState<'ACCOUNT_NUMBER' | 'NATIONAL_ID'>('ACCOUNT_NUMBER');
  const [blValue, setBlValue] = useState('');
  const [blReason, setBlReason] = useState('');
  const [addingBl, setAddingBl] = useState(false);

  // Review alert modal
  const [reviewTarget, setReviewTarget] = useState<{
    alert: AmlAlert;
    nextStatus: 'REVIEWED' | 'DISMISSED';
  } | null>(null);
  const [reviewNote, setReviewNote] = useState('');
  const [updatingAlert, setUpdatingAlert] = useState(false);

  const canDecide = user.role === 'ADMIN' || user.role === 'CHECKER';

  const loadAll = useCallback(async () => {
    setLoading(true);
    try {
      const [al, bl] = await Promise.all([
        api.getAmlAlerts(statusFilter || undefined),
        api.getBlacklist(),
      ]);
      setAlerts(al);
      setBlacklist(bl);
    } catch (err) {
      notify('error', err instanceof Error ? err.message : 'Lỗi tải dữ liệu AML / Blacklist');
    } finally {
      setLoading(false);
    }
  }, [notify, statusFilter]);

  useEffect(() => {
    void loadAll();
  }, [loadAll]);

  const handleAddBlacklist = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!blValue.trim() || !blReason.trim()) {
      notify('error', 'Vui lòng nhập giá trị và lý do đưa vào danh sách đen.');
      return;
    }
    setAddingBl(true);
    try {
      await api.addBlacklist({
        entry_type: entryType,
        value: blValue.trim(),
        reason: blReason.trim(),
      });
      notify('success', `Đã thêm ${blValue.trim()} vào danh sách đen AML.`);
      setBlValue('');
      setBlReason('');
      await loadAll();
    } catch (err) {
      notify('error', err instanceof Error ? err.message : 'Không thể thêm vào danh sách đen');
    } finally {
      setAddingBl(false);
    }
  };

  const handleDeleteBlacklist = async (id: number) => {
    try {
      await api.deleteBlacklist(id);
      notify('info', `Đã xóa mục #${id} khỏi danh sách đen.`);
      await loadAll();
    } catch (err) {
      notify('error', err instanceof Error ? err.message : 'Không thể xóa mục danh sách đen');
    }
  };

  const handleSubmitReview = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!reviewTarget) return;
    setUpdatingAlert(true);
    try {
      await api.updateAmlAlert(reviewTarget.alert.id, {
        status: reviewTarget.nextStatus,
        note: reviewNote.trim() || undefined,
      });
      notify(
        'success',
        `Đã cập nhật cảnh báo AML #${reviewTarget.alert.id} sang ${reviewTarget.nextStatus}.`
      );
      setReviewTarget(null);
      setReviewNote('');
      await loadAll();
    } catch (err) {
      notify('error', err instanceof Error ? err.message : 'Không thể cập nhật cảnh báo AML');
    } finally {
      setUpdatingAlert(false);
    }
  };

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 18 }}>
      <div className="flex-between">
        <div>
          <h2 style={{ margin: 0, fontSize: 20 }} className="flex-row">
            <ShieldAlert size={20} color="#b91c1c" />
            Phòng chống rửa tiền &amp; Gian lận (AML &amp; Blacklist)
          </h2>
          <div className="text-sm text-muted">
            Tự động chặn giao dịch danh sách đen, cảnh báo chia nhỏ giao dịch (STRUCTURING) và giao dịch lớn (LARGE_TX).
          </div>
        </div>
        <button
          type="button"
          className="btn btn-secondary btn-sm"
          onClick={() => void loadAll()}
          disabled={loading}
        >
          <RefreshCw size={14} /> Làm mới
        </button>
      </div>

      {/* AML Alerts */}
      <div className="card">
        <div className="card-header">
          <h3 className="card-title flex-row">
            <AlertOctagon size={18} color="#d97706" />
            Cảnh báo AML ({alerts.length})
          </h3>
          <select
            className="select"
            style={{ width: 170 }}
            value={statusFilter}
            onChange={(e) => setStatusFilter(e.target.value)}
            aria-label="Lọc trạng thái cảnh báo AML"
          >
            <option value="">Tất cả trạng thái</option>
            <option value="OPEN">Đang mở (OPEN)</option>
            <option value="REVIEWED">Đã rà soát (REVIEWED)</option>
            <option value="DISMISSED">Đã bỏ qua (DISMISSED)</option>
          </select>
        </div>

        <div className="table-wrap">
          <table>
            <thead>
              <tr>
                <th>ID</th>
                <th>Quy tắc / Mức độ</th>
                <th>Tài khoản / Khách hàng</th>
                <th className="text-right">Số tiền liên quan</th>
                <th>Chi tiết cảnh báo</th>
                <th>Trạng thái</th>
                <th>Thời gian</th>
                <th className="text-right">Xử lý</th>
              </tr>
            </thead>
            <tbody>
              {alerts.map((a) => (
                <tr key={a.id}>
                  <td className="mono fw-700">#{a.id}</td>
                  <td>
                    <div className="flex-row" style={{ gap: 5 }}>
                      <span className="badge badge-danger mono">{a.rule_code}</span>
                      <span className="badge badge-warning">{a.severity}</span>
                    </div>
                  </td>
                  <td>
                    <div className="mono fw-700">{a.account_number}</div>
                    <div className="text-xs text-muted">{a.customer_name}</div>
                  </td>
                  <td className="text-right num fw-700">{formatVND(a.amount)}</td>
                  <td style={{ maxWidth: 280 }}>
                    <div>{a.details}</div>
                    {a.note && (
                      <div className="text-xs text-muted" style={{ marginTop: 3 }}>
                        Ghi chú: {a.note}
                      </div>
                    )}
                  </td>
                  <td>
                    <span
                      className={
                        a.status === 'OPEN'
                          ? 'badge badge-danger'
                          : a.status === 'REVIEWED'
                            ? 'badge badge-success'
                            : 'badge badge-neutral'
                      }
                    >
                      {a.status}
                    </span>
                  </td>
                  <td className="text-xs text-muted">{formatDateTime(a.created_at)}</td>
                  <td className="text-right">
                    {a.status === 'OPEN' && canDecide ? (
                      <div className="flex-row" style={{ justifyContent: 'flex-end' }}>
                        <button
                          type="button"
                          className="btn btn-primary btn-sm"
                          onClick={() => {
                            setReviewTarget({ alert: a, nextStatus: 'REVIEWED' });
                            setReviewNote('Đã xác minh nguồn tiền hợp lệ');
                          }}
                        >
                          <CheckCircle2 size={13} /> Đã rà soát
                        </button>
                        <button
                          type="button"
                          className="btn btn-secondary btn-sm"
                          onClick={() => {
                            setReviewTarget({ alert: a, nextStatus: 'DISMISSED' });
                            setReviewNote('Cảnh báo giả');
                          }}
                        >
                          <XCircle size={13} /> Bỏ qua
                        </button>
                      </div>
                    ) : (
                      <span className="text-xs text-muted">
                        {a.status === 'OPEN' ? 'Chờ Checker/Admin' : 'Đã xử lý'}
                      </span>
                    )}
                  </td>
                </tr>
              ))}
              {!loading && alerts.length === 0 && (
                <tr>
                  <td colSpan={8} className="text-muted" style={{ textAlign: 'center', padding: 20 }}>
                    Chưa có cảnh báo AML nào.
                  </td>
                </tr>
              )}
            </tbody>
          </table>
        </div>
      </div>

      {/* Blacklist */}
      <div className="card">
        <div className="card-header">
          <h3 className="card-title flex-row">
            <Ban size={18} color="#b91c1c" />
            Danh sách đen (AML Blacklist — {blacklist.length})
          </h3>
        </div>

        {canDecide && (
          <form onSubmit={handleAddBlacklist} style={{ marginBottom: 16 }}>
            <div className="form-grid">
              <div className="field">
                <label htmlFor="bl-type">Loại định danh</label>
                <select
                  id="bl-type"
                  className="select"
                  value={entryType}
                  onChange={(e) =>
                    setEntryType(e.target.value as 'ACCOUNT_NUMBER' | 'NATIONAL_ID')
                  }
                >
                  <option value="ACCOUNT_NUMBER">Số tài khoản (ACCOUNT_NUMBER)</option>
                  <option value="NATIONAL_ID">Số CCCD (NATIONAL_ID)</option>
                </select>
              </div>
              <div className="field">
                <label htmlFor="bl-val">Giá trị chặn</label>
                <input
                  id="bl-val"
                  className="input mono"
                  placeholder="Ví dụ: 999888 hoặc 001099000999"
                  value={blValue}
                  onChange={(e) => setBlValue(e.target.value)}
                  required
                />
              </div>
              <div className="field">
                <label htmlFor="bl-reason">Lý do đưa vào danh sách đen</label>
                <input
                  id="bl-reason"
                  className="input"
                  placeholder="Nghi ngờ rửa tiền / Tài khoản giả mạo"
                  value={blReason}
                  onChange={(e) => setBlReason(e.target.value)}
                  required
                />
              </div>
            </div>
            <button type="submit" className="btn btn-danger" disabled={addingBl}>
              <Plus size={14} /> {addingBl ? 'Đang thêm...' : 'Thêm vào Danh sách đen'}
            </button>
          </form>
        )}

        <div className="table-wrap">
          <table>
            <thead>
              <tr>
                <th>ID</th>
                <th>Loại</th>
                <th>Giá trị</th>
                <th>Lý do</th>
                <th>Ngày tạo</th>
                {canDecide && <th className="text-right">Xóa</th>}
              </tr>
            </thead>
            <tbody>
              {blacklist.map((b) => (
                <tr key={b.id}>
                  <td className="mono fw-700">#{b.id}</td>
                  <td>
                    <span className={statusBadgeClass('FROZEN')}>{b.entry_type}</span>
                  </td>
                  <td className="mono fw-700">{b.value}</td>
                  <td>{b.reason}</td>
                  <td className="text-xs text-muted">{formatDateTime(b.created_at)}</td>
                  {canDecide && (
                    <td className="text-right">
                      <button
                        type="button"
                        className="btn btn-secondary btn-sm"
                        onClick={() => void handleDeleteBlacklist(b.id)}
                      >
                        <Trash2 size={13} /> Xóa
                      </button>
                    </td>
                  )}
                </tr>
              ))}
              {!loading && blacklist.length === 0 && (
                <tr>
                  <td colSpan={canDecide ? 6 : 5} className="text-muted" style={{ textAlign: 'center', padding: 18 }}>
                    Danh sách đen hiện đang trống.
                  </td>
                </tr>
              )}
            </tbody>
          </table>
        </div>
      </div>

      {/* Review Alert Modal */}
      <Modal
        open={Boolean(reviewTarget)}
        title={`Xử lý cảnh báo AML #${reviewTarget?.alert.id ?? ''} (${reviewTarget?.nextStatus ?? ''})`}
        onClose={() => setReviewTarget(null)}
      >
        <form onSubmit={handleSubmitReview}>
          <div className="field">
            <label htmlFor="aml-note">Ghi chú rà soát</label>
            <textarea
              id="aml-note"
              className="textarea"
              rows={3}
              value={reviewNote}
              onChange={(e) => setReviewNote(e.target.value)}
            />
          </div>
          <div className="flex-row" style={{ justifyContent: 'flex-end', marginTop: 12 }}>
            <button
              type="button"
              className="btn btn-secondary"
              onClick={() => setReviewTarget(null)}
            >
              Hủy
            </button>
            <button type="submit" className="btn btn-primary" disabled={updatingAlert}>
              {updatingAlert ? 'Đang lưu...' : 'Xác nhận'}
            </button>
          </div>
        </form>
      </Modal>
    </div>
  );
};
