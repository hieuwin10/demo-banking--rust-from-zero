import React, { useEffect, useState } from 'react';
import { Check, ClipboardCheck, RefreshCw, ShieldAlert, X } from 'lucide-react';
import { api } from '../../api';
import type { ApprovalRequest, User } from '../../types';
import {
  approvalStatusLabel,
  approvalTypeLabel,
  formatDateTime,
  formatVND,
  statusBadgeClass,
} from '../../utils/format';
import { Modal } from '../Modal';
import type { ToastKind } from '../Toast';

interface ApprovalsTabProps {
  user: User;
  notify: (kind: ToastKind, msg: string) => void;
  onDataChanged: () => void;
}

export const ApprovalsTab: React.FC<ApprovalsTabProps> = ({
  user,
  notify,
  onDataChanged,
}) => {
  const [approvals, setApprovals] = useState<ApprovalRequest[]>([]);
  const [loading, setLoading] = useState(true);
  const [filter, setFilter] = useState<'ALL' | 'PENDING' | 'APPROVED' | 'REJECTED'>('ALL');
  const [submittingId, setSubmittingId] = useState<number | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);

  // Reject modal
  const [rejectTarget, setRejectTarget] = useState<ApprovalRequest | null>(null);
  const [rejectReason, setRejectReason] = useState('');

  const loadApprovals = async () => {
    setLoading(true);
    try {
      const data = await api.getApprovals();
      setApprovals(data);
    } catch (err) {
      notify('error', err instanceof Error ? err.message : 'Lỗi tải danh sách duyệt lệnh');
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    void loadApprovals();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const handleApprove = async (item: ApprovalRequest) => {
    setActionError(null);
    setSubmittingId(item.id);
    try {
      await api.approveRequest(item.id);
      notify('success', `Đã phê duyệt lệnh #${item.id} (${approvalTypeLabel(item.request_type)}).`);
      await loadApprovals();
      onDataChanged();
    } catch (err) {
      const msg = err instanceof Error ? err.message : 'Phê duyệt thất bại';
      setActionError(`Lỗi duyệt lệnh #${item.id}: ${msg}`);
      notify('error', msg);
    } finally {
      setSubmittingId(null);
    }
  };

  const handleRejectSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!rejectTarget) return;
    if (!rejectReason.trim()) {
      notify('error', 'Vui lòng nhập lý do từ chối.');
      return;
    }
    setActionError(null);
    setSubmittingId(rejectTarget.id);
    try {
      await api.rejectRequest(rejectTarget.id, rejectReason.trim());
      notify('info', `Đã từ chối lệnh #${rejectTarget.id}.`);
      setRejectTarget(null);
      setRejectReason('');
      await loadApprovals();
      onDataChanged();
    } catch (err) {
      const msg = err instanceof Error ? err.message : 'Từ chối lệnh thất bại';
      setActionError(`Lỗi từ chối lệnh #${rejectTarget.id}: ${msg}`);
      notify('error', msg);
    } finally {
      setSubmittingId(null);
    }
  };

  const canDecide = user.role === 'CHECKER' || user.role === 'ADMIN';
  const filtered = approvals.filter((a) => (filter === 'ALL' ? true : a.status === filter));
  const pendingCount = approvals.filter((a) => a.status === 'PENDING').length;

  return (
    <div className="card">
      <div className="card-header">
        <div>
          <h2 className="card-title flex-row">
            <ClipboardCheck size={18} color="#d97706" />
            Hàng đợi Duyệt lệnh Maker–Checker ({pendingCount} chờ duyệt)
          </h2>
          <div className="text-sm text-muted">
            Nguyên tắc 4 mắt: Người kiểm soát (Checker) phải khác người lập lệnh (Maker).
          </div>
        </div>
        <div className="flex-row">
          <select
            className="select"
            style={{ width: 155 }}
            value={filter}
            onChange={(e) => setFilter(e.target.value as typeof filter)}
          >
            <option value="ALL">Tất cả ({approvals.length})</option>
            <option value="PENDING">Chờ duyệt ({pendingCount})</option>
            <option value="APPROVED">Đã duyệt</option>
            <option value="REJECTED">Từ chối</option>
          </select>
          <button
            type="button"
            className="btn btn-secondary btn-sm"
            onClick={() => void loadApprovals()}
          >
            <RefreshCw size={14} /> Làm mới
          </button>
        </div>
      </div>

      {actionError && (
        <div className="alert alert-danger flex-between">
          <div className="flex-row">
            <ShieldAlert size={18} />
            <span>{actionError}</span>
          </div>
          <button
            type="button"
            className="btn btn-ghost btn-sm"
            onClick={() => setActionError(null)}
          >
            Đóng
          </button>
        </div>
      )}

      {!canDecide && (
        <div className="alert alert-info">
          Bạn đang đăng nhập với vai trò <strong>{user.role}</strong>. Chỉ <strong>CHECKER</strong> hoặc <strong>ADMIN</strong> (khác người lập lệnh) mới được phê duyệt hoặc từ chối lệnh.
        </div>
      )}

      <div className="table-wrap">
        <table>
          <thead>
            <tr>
              <th>ID</th>
              <th>Loại yêu cầu</th>
              <th>Chi tiết nghiệp vụ</th>
              <th className="text-right">Số tiền</th>
              <th>Người lập (Maker)</th>
              <th>Trạng thái</th>
              <th>Người duyệt / Ghi chú</th>
              <th className="text-right">Thao tác</th>
            </tr>
          </thead>
          <tbody>
            {filtered.map((a) => {
              const isSelfMaker = a.maker_id === user.id;
              return (
                <tr key={a.id}>
                  <td className="mono fw-700">#{a.id}</td>
                  <td>
                    <span className="badge badge-info">{approvalTypeLabel(a.request_type)}</span>
                  </td>
                  <td style={{ maxWidth: 300 }}>
                    <div className="fw-600">{a.summary}</div>
                    <div className="text-xs text-muted">Tạo lúc: {formatDateTime(a.created_at)}</div>
                  </td>
                  <td className="text-right num fw-700">{formatVND(a.amount)}</td>
                  <td>
                    <div>{a.maker_name}</div>
                    {isSelfMaker && (
                      <span className="text-xs text-muted">(Lệnh do bạn lập)</span>
                    )}
                  </td>
                  <td>
                    <span className={statusBadgeClass(a.status)}>
                      {approvalStatusLabel(a.status)}
                    </span>
                  </td>
                  <td className="text-sm">
                    {a.checker_name ? (
                      <div>
                        <div>{a.checker_name}</div>
                        <div className="text-xs text-muted">{formatDateTime(a.decided_at)}</div>
                      </div>
                    ) : (
                      <span className="text-muted">—</span>
                    )}
                    {a.reject_reason && (
                      <div className="text-xs" style={{ color: '#b91c1c' }}>
                        Lý do: {a.reject_reason}
                      </div>
                    )}
                  </td>
                  <td className="text-right">
                    {a.status === 'PENDING' && canDecide ? (
                      <div className="flex-row" style={{ justifyContent: 'flex-end' }}>
                        <button
                          type="button"
                          className="btn btn-primary btn-sm"
                          disabled={submittingId === a.id}
                          onClick={() => void handleApprove(a)}
                          title={
                            isSelfMaker
                              ? 'Backend sẽ từ chối theo quy tắc 4 mắt nếu duyệt lệnh của chính mình'
                              : 'Phê duyệt lệnh'
                          }
                        >
                          <Check size={14} /> Phê duyệt
                        </button>
                        <button
                          type="button"
                          className="btn btn-danger btn-sm"
                          disabled={submittingId === a.id}
                          onClick={() => {
                            setRejectTarget(a);
                            setRejectReason('');
                          }}
                        >
                          <X size={14} /> Từ chối
                        </button>
                      </div>
                    ) : (
                      <span className="text-xs text-muted">
                        {a.status === 'PENDING' ? 'Chờ Checker' : 'Đã xử lý'}
                      </span>
                    )}
                  </td>
                </tr>
              );
            })}
            {!loading && filtered.length === 0 && (
              <tr>
                <td colSpan={8} className="text-muted" style={{ textAlign: 'center', padding: 20 }}>
                  Không có yêu cầu phê duyệt nào.
                </td>
              </tr>
            )}
          </tbody>
        </table>
      </div>

      <Modal
        open={Boolean(rejectTarget)}
        title={`Từ chối lệnh #${rejectTarget?.id ?? ''}`}
        onClose={() => setRejectTarget(null)}
      >
        <form onSubmit={handleRejectSubmit}>
          <div className="field">
            <label htmlFor="rej-reason">Lý do từ chối</label>
            <textarea
              id="rej-reason"
              className="textarea"
              rows={3}
              placeholder="Nhập lý do từ chối yêu cầu..."
              value={rejectReason}
              onChange={(e) => setRejectReason(e.target.value)}
              required
            />
          </div>
          <div className="flex-row" style={{ justifyContent: 'flex-end', marginTop: 12 }}>
            <button
              type="button"
              className="btn btn-secondary"
              onClick={() => setRejectTarget(null)}
            >
              Hủy
            </button>
            <button
              type="submit"
              className="btn btn-danger"
              disabled={submittingId !== null}
            >
              Xác nhận từ chối
            </button>
          </div>
        </form>
      </Modal>
    </div>
  );
};
