import React, { useEffect, useState } from 'react';
import { PiggyBank, Plus, RefreshCw, XCircle } from 'lucide-react';
import { api } from '../../api';
import type { Account, SavingsDeposit } from '../../types';
import {
  formatBps,
  formatDateTime,
  formatVND,
  savingsStatusLabel,
  statusBadgeClass,
} from '../../utils/format';
import { Modal } from '../Modal';
import type { ToastKind } from '../Toast';

interface SavingsTabProps {
  notify: (kind: ToastKind, msg: string) => void;
  onDataChanged: () => void;
}

const TERM_RATE_MAP: Record<number, number> = {
  3: 450,
  6: 550,
  12: 650,
};

export const SavingsTab: React.FC<SavingsTabProps> = ({ notify, onDataChanged }) => {
  const [savings, setSavings] = useState<SavingsDeposit[]>([]);
  const [accounts, setAccounts] = useState<Account[]>([]);
  const [loading, setLoading] = useState(true);

  const [openModal, setOpenModal] = useState(false);
  const [sourceAccId, setSourceAccId] = useState<number>(0);
  const [principal, setPrincipal] = useState('10000000');
  const [termMonths, setTermMonths] = useState<number>(12);
  const [submitting, setSubmitting] = useState(false);

  const loadAll = async () => {
    setLoading(true);
    try {
      const [sv, acc] = await Promise.all([api.getSavings(), api.getAccounts()]);
      setSavings(sv);
      setAccounts(acc);
      if (acc.length > 0 && !sourceAccId) {
        setSourceAccId(acc[0].id);
      }
    } catch (err) {
      notify('error', err instanceof Error ? err.message : 'Lỗi tải danh sách tiết kiệm');
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    void loadAll();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const handleOpenSavings = async (e: React.FormEvent) => {
    e.preventDefault();
    const amt = Number(principal);
    if (!amt || amt <= 0) {
      notify('error', 'Số tiền gửi tiết kiệm phải lớn hơn 0.');
      return;
    }
    setSubmitting(true);
    try {
      const created = await api.openSavings({
        source_account_id: Number(sourceAccId),
        principal: amt,
        term_months: Number(termMonths),
      });
      notify('success', `Đã mở sổ tiết kiệm ${created.deposit_code} (${formatVND(amt)}).`);
      setOpenModal(false);
      await loadAll();
      onDataChanged();
    } catch (err) {
      notify('error', err instanceof Error ? err.message : 'Không thể mở sổ tiết kiệm');
    } finally {
      setSubmitting(false);
    }
  };

  const handleCloseSavings = async (item: SavingsDeposit) => {
    setSubmitting(true);
    try {
      await api.closeSavings(item.id);
      notify(
        'success',
        `Đã tất toán sổ ${item.deposit_code}: gốc ${formatVND(item.principal)} + lãi ${formatVND(item.accrued_interest)}.`
      );
      await loadAll();
      onDataChanged();
    } catch (err) {
      notify('error', err instanceof Error ? err.message : 'Không thể tất toán sổ tiết kiệm');
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <div className="card">
      <div className="card-header">
        <h2 className="card-title flex-row">
          <PiggyBank size={18} color="#0f766e" />
          Tiết kiệm có kỳ hạn ({savings.length})
        </h2>
        <div className="flex-row">
          <button type="button" className="btn btn-secondary btn-sm" onClick={() => void loadAll()}>
            <RefreshCw size={14} /> Làm mới
          </button>
          <button
            type="button"
            className="btn btn-primary btn-sm"
            onClick={() => setOpenModal(true)}
            disabled={accounts.length === 0}
          >
            <Plus size={14} /> Mở sổ tiết kiệm
          </button>
        </div>
      </div>

      <div className="table-wrap">
        <table>
          <thead>
            <tr>
              <th>Mã sổ</th>
              <th>Khách hàng</th>
              <th>TK nguồn</th>
              <th className="text-right">Số tiền gốc</th>
              <th>Kỳ hạn / Lãi suất</th>
              <th className="text-right">Lãi dự thu</th>
              <th>Ngày gửi / Đáo hạn</th>
              <th>Trạng thái</th>
              <th className="text-right">Thao tác</th>
            </tr>
          </thead>
          <tbody>
            {savings.map((s) => (
              <tr key={s.id}>
                <td className="mono fw-700">{s.deposit_code}</td>
                <td className="fw-600">{s.customer_name}</td>
                <td className="mono">{s.source_account_number}</td>
                <td className="text-right num fw-700">{formatVND(s.principal)}</td>
                <td>
                  <div>{s.term_months} tháng</div>
                  <div className="text-xs text-muted">{formatBps(s.annual_rate_bps)}/năm</div>
                </td>
                <td className="text-right num fw-600" style={{ color: '#15803d' }}>
                  <div>{formatVND(s.accrued_interest)}</div>
                  <div className="text-xs text-muted">{s.days_elapsed} ngày</div>
                </td>
                <td className="text-sm">
                  <div>{formatDateTime(s.start_date)}</div>
                  <div className="text-xs text-muted">ĐH: {formatDateTime(s.maturity_date)}</div>
                </td>
                <td>
                  <span className={statusBadgeClass(s.status)}>{savingsStatusLabel(s.status)}</span>
                </td>
                <td className="text-right">
                  {s.status === 'ACTIVE' ? (
                    <button
                      type="button"
                      className="btn btn-secondary btn-sm"
                      disabled={submitting}
                      onClick={() => void handleCloseSavings(s)}
                    >
                      <XCircle size={14} /> Tất toán
                    </button>
                  ) : (
                    <span className="text-muted text-xs">Đã đóng</span>
                  )}
                </td>
              </tr>
            ))}
            {!loading && savings.length === 0 && (
              <tr>
                <td colSpan={9} className="text-muted" style={{ textAlign: 'center', padding: 20 }}>
                  Chưa có sổ tiết kiệm nào. Hãy nhấn &ldquo;Mở sổ tiết kiệm&rdquo; để tạo mới.
                </td>
              </tr>
            )}
          </tbody>
        </table>
      </div>

      <Modal open={openModal} title="Mở sổ tiết kiệm có kỳ hạn" onClose={() => setOpenModal(false)}>
        <form onSubmit={handleOpenSavings}>
          <div className="field">
            <label htmlFor="sv-acc">Tài khoản thanh toán trích tiền</label>
            <select
              id="sv-acc"
              className="select"
              value={sourceAccId}
              onChange={(e) => setSourceAccId(Number(e.target.value))}
            >
              {accounts.map((a) => (
                <option key={a.id} value={a.id}>
                  {a.account_number} — {a.customer_name} (Số dư: {formatVND(a.balance)})
                </option>
              ))}
            </select>
          </div>

          <div className="form-grid">
            <div className="field">
              <label htmlFor="sv-principal">Số tiền gửi (VND)</label>
              <input
                id="sv-principal"
                className="input num"
                type="number"
                min={100000}
                step={100000}
                value={principal}
                onChange={(e) => setPrincipal(e.target.value)}
                required
              />
            </div>

            <div className="field">
              <label htmlFor="sv-term">Kỳ hạn gửi</label>
              <select
                id="sv-term"
                className="select"
                value={termMonths}
                onChange={(e) => setTermMonths(Number(e.target.value))}
              >
                <option value={3}>3 tháng — {formatBps(TERM_RATE_MAP[3])}/năm</option>
                <option value={6}>6 tháng — {formatBps(TERM_RATE_MAP[6])}/năm</option>
                <option value={12}>12 tháng — {formatBps(TERM_RATE_MAP[12])}/năm</option>
              </select>
            </div>
          </div>

          <div className="alert alert-info">
            Lãi suất áp dụng: <strong>{formatBps(TERM_RATE_MAP[termMonths] ?? 650)}/năm</strong>. Hệ thống hạch toán kép <code className="mono">DR 2000 / CR 2100</code> và dự thu lãi hàng ngày khi chạy Chốt ngày (EOD).
          </div>

          <div className="flex-row" style={{ justifyContent: 'flex-end', marginTop: 14 }}>
            <button type="button" className="btn btn-secondary" onClick={() => setOpenModal(false)}>
              Hủy
            </button>
            <button type="submit" className="btn btn-primary" disabled={submitting}>
              {submitting ? 'Đang mở sổ...' : 'Xác nhận mở sổ'}
            </button>
          </div>
        </form>
      </Modal>
    </div>
  );
};
