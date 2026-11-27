import React, { useEffect, useState } from 'react';
import {
  ArrowDownCircle,
  ArrowLeftRight,
  ArrowUpCircle,
  CopyCheck,
  Download,
  FileText,
  RefreshCw,
  Search,
} from 'lucide-react';
import { api, downloadAccountEntriesCsv } from '../../api';
import type {
  Account,
  AccountEntry,
  AccountLookup,
  DashboardData,
  TransferResponse,
  User,
} from '../../types';
import {
  formatDateTime,
  formatMoney,
  formatVND,
  newIdempotencyKey,
  statusBadgeClass,
} from '../../utils/format';
import { Modal } from '../Modal';
import type { ToastKind } from '../Toast';

interface AccountsTabProps {
  user: User;
  dashboard: DashboardData | null;
  notify: (kind: ToastKind, msg: string) => void;
  onDataChanged: () => void;
}

export const AccountsTab: React.FC<AccountsTabProps> = ({
  user,
  dashboard,
  notify,
  onDataChanged,
}) => {
  const [accounts, setAccounts] = useState<Account[]>([]);
  const [loading, setLoading] = useState(true);
  const [search, setSearch] = useState('');

  // Deposit / Withdraw Modal
  const [cashModal, setCashModal] = useState<{ mode: 'deposit' | 'withdraw'; account: Account } | null>(
    null
  );
  const [cashAmount, setCashAmount] = useState('');
  const [cashDesc, setCashDesc] = useState('');
  const [cashSubmitting, setCashSubmitting] = useState(false);
  const [cashFeedback, setCashFeedback] = useState<{ kind: 'warning' | 'danger' | 'success'; text: string } | null>(
    null
  );

  // Transfer Modal
  const [transferOpen, setTransferOpen] = useState(false);
  const [fromAcc, setFromAcc] = useState('');
  const [toAcc, setToAcc] = useState('');
  const [lookupInfo, setLookupInfo] = useState<AccountLookup | null>(null);
  const [lookupErr, setLookupErr] = useState<string | null>(null);
  const [trAmount, setTrAmount] = useState('');
  const [trDesc, setTrDesc] = useState('Chuyển khoản nội bộ');
  const [idemKey, setIdemKey] = useState(newIdempotencyKey('BO'));
  const [trSubmitting, setTrSubmitting] = useState(false);
  const [lastTransfer, setLastTransfer] = useState<{
    payload: {
      from_account_number: string;
      to_account_number: string;
      amount: number;
      description: string;
      idempotency_key: string;
    };
    res: TransferResponse;
  } | null>(null);

  // Statement Modal
  const [stmtAccount, setStmtAccount] = useState<Account | null>(null);
  const [entries, setEntries] = useState<AccountEntry[]>([]);
  const [loadingStmt, setLoadingStmt] = useState(false);

  // Latest pending approval alert banner on page
  const [pendingNotice, setPendingNotice] = useState<string | null>(null);

  const loadAccounts = async () => {
    setLoading(true);
    try {
      const list = await api.getAccounts();
      setAccounts(list);
      if (list.length > 0 && !fromAcc) {
        setFromAcc(list[0].account_number);
      }
    } catch (err) {
      notify('error', err instanceof Error ? err.message : 'Lỗi tải danh sách tài khoản');
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    void loadAccounts();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const openCashModal = (mode: 'deposit' | 'withdraw', account: Account) => {
    setCashModal({ mode, account });
    setCashAmount('');
    setCashDesc(mode === 'deposit' ? 'Nạp tiền mặt tại quầy' : 'Rút tiền mặt tại quầy');
    setCashFeedback(null);
  };

  const handleCashSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!cashModal) return;
    const amt = Number(cashAmount);
    if (!amt || amt <= 0) {
      setCashFeedback({ kind: 'danger', text: 'Số tiền phải lớn hơn 0.' });
      return;
    }
    setCashSubmitting(true);
    setCashFeedback(null);
    try {
      if (cashModal.mode === 'deposit') {
        await api.deposit(cashModal.account.id, amt, cashDesc.trim());
        notify('success', `Đã nạp ${formatVND(amt)} vào TK ${cashModal.account.account_number}.`);
        setCashModal(null);
      } else {
        const res = await api.withdraw(cashModal.account.id, amt, cashDesc.trim());
        if (res.status === 'PENDING_APPROVAL') {
          const msg = `Lệnh rút ${formatVND(amt)} từ TK ${cashModal.account.account_number} đã chuyển sang trạng thái PENDING_APPROVAL (Mã duyệt #${res.approval_id ?? '—'}) — Số dư chưa bị trừ cho đến khi Checker phê duyệt.`;
          setPendingNotice(msg);
          notify('warning', msg);
          setCashModal(null);
        } else {
          notify('success', `Đã rút ${formatVND(amt)} từ TK ${cashModal.account.account_number}.`);
          setCashModal(null);
        }
      }
      await loadAccounts();
      onDataChanged();
    } catch (err) {
      const msg = err instanceof Error ? err.message : 'Giao dịch thất bại';
      setCashFeedback({ kind: 'danger', text: msg });
      notify('error', msg);
    } finally {
      setCashSubmitting(false);
    }
  };

  const handleLookup = async (accNum: string) => {
    const clean = accNum.trim();
    if (!clean) {
      setLookupInfo(null);
      setLookupErr(null);
      return;
    }
    try {
      const info = await api.lookupAccount(clean);
      setLookupInfo(info);
      setLookupErr(null);
    } catch (err) {
      setLookupInfo(null);
      setLookupErr(err instanceof Error ? err.message : 'Không tìm thấy tài khoản nhận');
    }
  };

  const openTransferModal = () => {
    setTransferOpen(true);
    setIdemKey(newIdempotencyKey('BO'));
    setLastTransfer(null);
    setLookupInfo(null);
    setLookupErr(null);
    if (accounts.length > 0 && !fromAcc) {
      setFromAcc(accounts[0].account_number);
    }
    if (accounts.length > 1 && !toAcc) {
      setToAcc(accounts[1].account_number);
    }
  };

  const handleTransferSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    const amt = Number(trAmount);
    if (!amt || amt <= 0) {
      notify('error', 'Số tiền chuyển phải lớn hơn 0.');
      return;
    }
    setTrSubmitting(true);
    const payload = {
      from_account_number: fromAcc.trim(),
      to_account_number: toAcc.trim(),
      amount: amt,
      description: trDesc.trim() || 'Chuyển khoản',
      idempotency_key: idemKey.trim() || newIdempotencyKey('BO'),
    };
    try {
      const res = await api.transfer(payload);
      setLastTransfer({ payload, res });
      if (res.idempotent_replay) {
        notify(
          'info',
          `Idempotency Replay! Giao dịch #${res.transfer_id} được phát lại an toàn (không trừ tiền 2 lần).`
        );
      } else {
        notify('success', `Chuyển khoản thành công ${formatVND(amt)} (Mã GD #${res.transfer_id}).`);
      }
      await loadAccounts();
      onDataChanged();
    } catch (err) {
      notify('error', err instanceof Error ? err.message : 'Chuyển khoản thất bại');
    } finally {
      setTrSubmitting(false);
    }
  };

  const handleReplayTransfer = async () => {
    if (!lastTransfer) return;
    setTrSubmitting(true);
    try {
      const res = await api.transfer(lastTransfer.payload);
      setLastTransfer({ payload: lastTransfer.payload, res });
      notify(
        res.idempotent_replay ? 'info' : 'success',
        res.idempotent_replay
          ? `Idempotency Replay thành công: idempotent_replay = true (GD #${res.transfer_id}).`
          : `Giao dịch hoàn tất #${res.transfer_id}.`
      );
      await loadAccounts();
    } catch (err) {
      notify('error', err instanceof Error ? err.message : 'Lỗi replay');
    } finally {
      setTrSubmitting(false);
    }
  };

  const openStatement = async (account: Account) => {
    setStmtAccount(account);
    setEntries([]);
    setLoadingStmt(true);
    try {
      const data = await api.getAccountEntries(account.id);
      setEntries(data);
    } catch (err) {
      notify('error', err instanceof Error ? err.message : 'Không thể tải sao kê');
    } finally {
      setLoadingStmt(false);
    }
  };

  const filtered = accounts.filter((a) => {
    const q = search.trim().toLowerCase();
    if (!q) return true;
    return (
      a.account_number.toLowerCase().includes(q) ||
      a.customer_name.toLowerCase().includes(q) ||
      a.branch_name.toLowerCase().includes(q)
    );
  });

  return (
    <div className="card">
      <div className="card-header">
        <div>
          <h2 className="card-title">Tài khoản thanh toán &amp; Giao dịch tại quầy</h2>
          {dashboard && (
            <div className="text-sm text-muted">
              Ngưỡng duyệt 4 mắt (Maker): <strong>{formatVND(dashboard.maker_checker_threshold)}</strong> • Số dư tối thiểu: <strong>{formatVND(dashboard.min_balance)}</strong>
            </div>
          )}
        </div>
        <div className="flex-row">
          <input
            className="input"
            style={{ width: 230 }}
            placeholder="Tìm số TK, tên khách hàng..."
            value={search}
            onChange={(e) => setSearch(e.target.value)}
          />
          <button type="button" className="btn btn-secondary btn-sm" onClick={() => void loadAccounts()}>
            <RefreshCw size={14} /> Làm mới
          </button>
          <button type="button" className="btn btn-accent btn-sm" onClick={openTransferModal}>
            <ArrowLeftRight size={14} /> Chuyển khoản
          </button>
        </div>
      </div>

      {pendingNotice && (
        <div className="alert alert-warning flex-between">
          <div>
            <span className="badge badge-warning" style={{ marginRight: 8 }}>
              PENDING_APPROVAL
            </span>
            <span>{pendingNotice}</span>
          </div>
          <button
            type="button"
            className="btn btn-ghost btn-sm"
            onClick={() => setPendingNotice(null)}
          >
            Đóng
          </button>
        </div>
      )}

      <div className="table-wrap">
        <table>
          <thead>
            <tr>
              <th>Số tài khoản</th>
              <th>Chủ tài khoản</th>
              <th>Chi nhánh</th>
              <th>Tiền tệ</th>
              <th className="text-right">Số dư khả dụng</th>
              <th>Bằng chữ</th>
              <th>Trạng thái</th>
              <th className="text-right">Nghiệp vụ</th>
            </tr>
          </thead>
          <tbody>
            {filtered.map((acc) => (
              <tr key={acc.id}>
                <td className="mono fw-700">{acc.account_number}</td>
                <td className="fw-600">{acc.customer_name}</td>
                <td>{acc.branch_name}</td>
                <td>
                  <span className="badge badge-info mono">{acc.currency ?? 'VND'}</span>
                </td>
                <td className="text-right num fw-700" style={{ color: '#0f766e' }}>
                  {formatMoney(acc.balance, acc.currency)}
                </td>
                <td className="text-sm text-muted" style={{ maxWidth: 260 }}>
                  {acc.balance_words}
                </td>
                <td>
                  <span className={statusBadgeClass(acc.status)}>{acc.status}</span>
                </td>
                <td className="text-right">
                  <div className="flex-row" style={{ justifyContent: 'flex-end' }}>
                    <button
                      type="button"
                      className="btn btn-secondary btn-sm"
                      onClick={() => openCashModal('deposit', acc)}
                    >
                      <ArrowDownCircle size={14} color="#15803d" /> Nạp tiền
                    </button>
                    <button
                      type="button"
                      className="btn btn-secondary btn-sm"
                      onClick={() => openCashModal('withdraw', acc)}
                    >
                      <ArrowUpCircle size={14} color="#b91c1c" /> Rút tiền
                    </button>
                    <button
                      type="button"
                      className="btn btn-secondary btn-sm"
                      onClick={() => void openStatement(acc)}
                    >
                      <FileText size={14} /> Sao kê
                    </button>
                  </div>
                </td>
              </tr>
            ))}
            {!loading && filtered.length === 0 && (
              <tr>
                <td colSpan={8} className="text-muted" style={{ textAlign: 'center', padding: 20 }}>
                  Không có tài khoản nào.
                </td>
              </tr>
            )}
          </tbody>
        </table>
      </div>

      {/* Deposit / Withdraw Modal */}
      <Modal
        open={Boolean(cashModal)}
        title={
          cashModal?.mode === 'deposit'
            ? `Nạp tiền vào TK ${cashModal.account.account_number}`
            : `Rút tiền từ TK ${cashModal?.account.account_number ?? ''}`
        }
        onClose={() => setCashModal(null)}
      >
        {cashModal && (
          <form onSubmit={handleCashSubmit}>
            <div className="alert alert-info">
              <div>
                Chủ tài khoản: <strong>{cashModal.account.customer_name}</strong> • Số dư hiện tại:{' '}
                <strong className="num">{formatVND(cashModal.account.balance)}</strong>
                {cashModal.mode === 'withdraw' &&
                  user.role === 'MAKER' &&
                  dashboard && (
                    <div className="text-sm" style={{ marginTop: 4 }}>
                      Lưu ý: Giao dịch viên (Maker) rút từ{' '}
                      <strong>{formatVND(dashboard.maker_checker_threshold)}</strong> trở lên sẽ tự động
                      chuyển sang hàng đợi duyệt 4 mắt (<strong>PENDING_APPROVAL</strong>).
                    </div>
                  )}
              </div>
            </div>

            {cashFeedback && (
              <div className={`alert alert-${cashFeedback.kind}`}>{cashFeedback.text}</div>
            )}

            <div className="field">
              <label htmlFor="cash-amount">Số tiền (VND)</label>
              <input
                id="cash-amount"
                className="input num"
                type="number"
                min={1000}
                step={1000}
                placeholder="Ví dụ: 25000000"
                value={cashAmount}
                onChange={(e) => setCashAmount(e.target.value)}
                required
              />
            </div>

            <div className="field">
              <label htmlFor="cash-desc">Diễn giải giao dịch</label>
              <input
                id="cash-desc"
                className="input"
                value={cashDesc}
                onChange={(e) => setCashDesc(e.target.value)}
              />
            </div>

            <div className="flex-row" style={{ justifyContent: 'flex-end', marginTop: 14 }}>
              <button
                type="button"
                className="btn btn-secondary"
                onClick={() => setCashModal(null)}
              >
                Hủy
              </button>
              <button type="submit" className="btn btn-primary" disabled={cashSubmitting}>
                {cashSubmitting
                  ? 'Đang xử lý...'
                  : cashModal.mode === 'deposit'
                    ? 'Xác nhận nạp tiền'
                    : 'Xác nhận rút tiền'}
              </button>
            </div>
          </form>
        )}
      </Modal>

      {/* Transfer Modal */}
      <Modal
        open={transferOpen}
        title="Chuyển khoản nội bộ (Idempotency)"
        onClose={() => setTransferOpen(false)}
      >
        <form onSubmit={handleTransferSubmit}>
          <div className="field">
            <label htmlFor="tr-from">Tài khoản nguồn</label>
            <select
              id="tr-from"
              className="select"
              value={fromAcc}
              onChange={(e) => setFromAcc(e.target.value)}
            >
              {accounts.map((a) => (
                <option key={a.id} value={a.account_number}>
                  {a.account_number} — {a.customer_name} ({formatVND(a.balance)})
                </option>
              ))}
            </select>
          </div>

          <div className="field">
            <label htmlFor="tr-to">Số tài khoản nhận</label>
            <div className="flex-row" style={{ flexWrap: 'nowrap' }}>
              <input
                id="tr-to"
                className="input mono"
                placeholder="Nhập số tài khoản nhận (vd: 100002)"
                value={toAcc}
                onChange={(e) => {
                  setToAcc(e.target.value);
                  setLookupInfo(null);
                  setLookupErr(null);
                }}
                onBlur={() => void handleLookup(toAcc)}
                required
              />
              <button
                type="button"
                className="btn btn-secondary"
                onClick={() => void handleLookup(toAcc)}
              >
                <Search size={14} /> Tra cứu
              </button>
            </div>
            {lookupInfo && (
              <div className="alert alert-success" style={{ marginTop: 8, marginBottom: 0 }}>
                <span>
                  Người nhận: <strong>{lookupInfo.customer_name}</strong> ({lookupInfo.branch_name}) —{' '}
                  {lookupInfo.status}
                </span>
              </div>
            )}
            {lookupErr && (
              <div className="alert alert-danger" style={{ marginTop: 8, marginBottom: 0 }}>
                <span>{lookupErr}</span>
              </div>
            )}
          </div>

          <div className="form-grid">
            <div className="field">
              <label htmlFor="tr-amount">Số tiền chuyển (VND)</label>
              <input
                id="tr-amount"
                className="input num"
                type="number"
                min={1000}
                step={1000}
                value={trAmount}
                onChange={(e) => setTrAmount(e.target.value)}
                required
              />
            </div>
            <div className="field">
              <label htmlFor="tr-idem">Idempotency Key</label>
              <div className="flex-row" style={{ flexWrap: 'nowrap' }}>
                <input
                  id="tr-idem"
                  className="input mono text-xs"
                  value={idemKey}
                  onChange={(e) => setIdemKey(e.target.value)}
                  required
                />
                <button
                  type="button"
                  className="btn btn-secondary btn-sm"
                  onClick={() => setIdemKey(newIdempotencyKey('BO'))}
                >
                  Tạo mới
                </button>
              </div>
            </div>
          </div>

          <div className="field">
            <label htmlFor="tr-desc">Nội dung chuyển khoản</label>
            <input
              id="tr-desc"
              className="input"
              value={trDesc}
              onChange={(e) => setTrDesc(e.target.value)}
            />
          </div>

          {lastTransfer && (
            <div className="alert alert-info flex-between">
              <div>
                <div>
                  GD <strong>#{lastTransfer.res.transfer_id}</strong> •{' '}
                  <code>idempotent_replay: {String(lastTransfer.res.idempotent_replay)}</code>
                </div>
                <div className="text-xs">
                  Số dư nguồn mới: {formatVND(lastTransfer.res.from_balance)}
                  {(lastTransfer.res.fee ?? 0) > 0 && (
                    <> • Phí chuyển khoản: <strong>{formatVND(lastTransfer.res.fee)}</strong></>
                  )}
                </div>
              </div>
              <button
                type="button"
                className="btn btn-secondary btn-sm"
                onClick={() => void handleReplayTransfer()}
                disabled={trSubmitting}
              >
                <CopyCheck size={14} /> Thử gửi lại (Test Replay)
              </button>
            </div>
          )}

          <div className="flex-row" style={{ justifyContent: 'flex-end', marginTop: 14 }}>
            <button
              type="button"
              className="btn btn-secondary"
              onClick={() => setTransferOpen(false)}
            >
              Đóng
            </button>
            <button type="submit" className="btn btn-primary" disabled={trSubmitting}>
              {trSubmitting ? 'Đang chuyển...' : 'Thực hiện chuyển khoản'}
            </button>
          </div>
        </form>
      </Modal>

      {/* Statement Modal */}
      <Modal
        open={Boolean(stmtAccount)}
        title={`Sao kê tài khoản ${stmtAccount?.account_number ?? ''} — ${stmtAccount?.customer_name ?? ''}`}
        onClose={() => setStmtAccount(null)}
        size="lg"
      >
        {stmtAccount && (
          <div>
            <div className="alert alert-info flex-between">
              <div>
                Số dư hiện tại: <strong className="num">{formatVND(stmtAccount.balance)}</strong>
                <div className="text-xs" style={{ fontStyle: 'italic' }}>
                  ({stmtAccount.balance_words})
                </div>
              </div>
              <div className="flex-row">
                <button
                  type="button"
                  className="btn btn-secondary btn-sm"
                  onClick={() =>
                    void downloadAccountEntriesCsv(stmtAccount.id, stmtAccount.account_number).catch(
                      (err) =>
                        notify('error', err instanceof Error ? err.message : 'Lỗi tải CSV')
                    )
                  }
                >
                  <Download size={14} /> Xuất CSV
                </button>
                <span className={statusBadgeClass(stmtAccount.status)}>{stmtAccount.status}</span>
              </div>
            </div>

            {loadingStmt ? (
              <p className="text-muted">Đang tải lịch sử giao dịch...</p>
            ) : (
              <div className="table-wrap">
                <table>
                  <thead>
                    <tr>
                      <th>Thời gian</th>
                      <th>Loại</th>
                      <th className="text-right">Số tiền</th>
                      <th>Bằng chữ</th>
                      <th className="text-right">Số dư sau GD</th>
                      <th>Nội dung</th>
                    </tr>
                  </thead>
                  <tbody>
                    {entries.map((en) => (
                      <tr key={en.id}>
                        <td className="text-sm text-muted">{formatDateTime(en.created_at)}</td>
                        <td>
                          <span className={statusBadgeClass(en.direction)}>{en.direction}</span>
                        </td>
                        <td className="text-right num fw-600">{formatVND(en.amount)}</td>
                        <td className="text-xs text-muted">{en.amount_words}</td>
                        <td className="text-right num">{formatVND(en.balance_after)}</td>
                        <td>{en.description}</td>
                      </tr>
                    ))}
                    {entries.length === 0 && (
                      <tr>
                        <td colSpan={6} className="text-muted" style={{ textAlign: 'center', padding: 18 }}>
                          Chưa có phát sinh giao dịch nào.
                        </td>
                      </tr>
                    )}
                  </tbody>
                </table>
              </div>
            )}
          </div>
        )}
      </Modal>
    </div>
  );
};
