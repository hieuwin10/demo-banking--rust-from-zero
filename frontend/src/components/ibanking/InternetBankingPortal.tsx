import React, { useCallback, useEffect, useState } from 'react';
import {
  ArrowLeftRight,
  CalendarClock,
  CheckCircle2,
  CopyCheck,
  CreditCard,
  Download,
  FileText,
  Home,
  KeyRound,
  Landmark,
  Lock,
  LogOut,
  PiggyBank,
  Plus,
  Receipt,
  RefreshCw,
  Search,
  Send,
  ShoppingBag,
  Unlock,
  XCircle,
} from 'lucide-react';
import { api, downloadAccountEntriesCsv } from '../../api';
import type {
  Account,
  AccountEntry,
  AccountLookup,
  BillPayment,
  Card,
  CardTransaction,
  Loan,
  LoanMethod,
  LoanScheduleItem,
  SavingsDeposit,
  TransferResponse,
  User,
} from '../../types';
import {
  formatBps,
  formatDateTime,
  formatMoney,
  formatVND,
  loanStatusLabel,
  newIdempotencyKey,
  savingsStatusLabel,
  statusBadgeClass,
} from '../../utils/format';
import { Modal } from '../Modal';
import { NotificationBell } from '../NotificationBell';
import { SecurityModal } from '../SecurityModal';
import type { ToastKind } from '../Toast';

interface InternetBankingPortalProps {
  user: User;
  onLogout: () => void;
  notify: (kind: ToastKind, msg: string) => void;
}

type IbTab = 'home' | 'transfer' | 'savings' | 'loans' | 'cards' | 'bills';

const TERM_RATE_MAP: Record<number, number> = {
  3: 450,
  6: 550,
  12: 650,
};

export const InternetBankingPortal: React.FC<InternetBankingPortalProps> = ({
  user,
  onLogout,
  notify,
}) => {
  const [activeTab, setActiveTab] = useState<IbTab>('home');
  const [accounts, setAccounts] = useState<Account[]>([]);
  const [selectedAccountId, setSelectedAccountId] = useState<number>(0);
  const [entries, setEntries] = useState<AccountEntry[]>([]);
  const [savings, setSavings] = useState<SavingsDeposit[]>([]);
  const [loans, setLoans] = useState<Loan[]>([]);
  const [loading, setLoading] = useState(true);
  const [securityOpen, setSecurityOpen] = useState(false);

  // Transfer form state
  const [fromAcc, setFromAcc] = useState('');
  const [toAcc, setToAcc] = useState('');
  const [lookupInfo, setLookupInfo] = useState<AccountLookup | null>(null);
  const [lookupErr, setLookupErr] = useState<string | null>(null);
  const [lookupLoading, setLookupLoading] = useState(false);
  const [trAmount, setTrAmount] = useState('');
  const [trDesc, setTrDesc] = useState('Chuyển khoản Internet Banking');
  const [idemKey, setIdemKey] = useState(newIdempotencyKey('IB'));
  const [trSubmitting, setTrSubmitting] = useState(false);
  const [lastReceipt, setLastReceipt] = useState<{
    payload: {
      from_account_number: string;
      to_account_number: string;
      amount: number;
      description: string;
      idempotency_key: string;
    };
    res: TransferResponse;
    recipientName?: string;
  } | null>(null);

  // Savings modal
  const [svModalOpen, setSvModalOpen] = useState(false);
  const [svAccId, setSvAccId] = useState<number>(0);
  const [svPrincipal, setSvPrincipal] = useState('5000000');
  const [svTerm, setSvTerm] = useState(12);
  const [svSubmitting, setSvSubmitting] = useState(false);

  // Loan modal & schedule
  const [loanModalOpen, setLoanModalOpen] = useState(false);
  const [lnAccId, setLnAccId] = useState<number>(0);
  const [lnPrincipal, setLnPrincipal] = useState('20000000');
  const [lnRateBps, setLnRateBps] = useState('1200');
  const [lnTerm, setLnTerm] = useState('6');
  const [lnMethod, setLnMethod] = useState<LoanMethod>('DECLINING');
  const [lnSubmitting, setLnSubmitting] = useState(false);

  const [schedLoan, setSchedLoan] = useState<Loan | null>(null);
  const [schedule, setSchedule] = useState<LoanScheduleItem[]>([]);
  const [loadingSched, setLoadingSched] = useState(false);

  // Wave 3: Customer Cards & Bill Pay
  const [cards, setCards] = useState<Card[]>([]);
  const [bills, setBills] = useState<BillPayment[]>([]);
  const [issueCardType, setIssueCardType] = useState<'DEBIT' | 'CREDIT'>('DEBIT');
  const [issueCardLimit, setIssueCardLimit] = useState('10000000');
  const [cardBusy, setCardBusy] = useState(false);
  const [spendTarget, setSpendTarget] = useState<Card | null>(null);
  const [spendAmt, setSpendAmt] = useState('500000');
  const [spendMerch, setSpendMerch] = useState('WinMart');
  const [txCard, setTxCard] = useState<Card | null>(null);
  const [cardTxs, setCardTxs] = useState<CardTransaction[]>([]);
  const [billAccId, setBillAccId] = useState<number>(0);
  const [billProvider, setBillProvider] = useState('Điện EVN');
  const [billCode, setBillCode] = useState('EVN-KH-1001');
  const [billAmt, setBillAmt] = useState('350000');
  const [billBusy, setBillBusy] = useState(false);

  const loadEntriesFor = useCallback(
    async (accId: number) => {
      if (!accId) return;
      try {
        const list = await api.getAccountEntries(accId);
        setEntries(list);
      } catch (err) {
        notify('error', err instanceof Error ? err.message : 'Không thể tải sao kê');
      }
    },
    [notify]
  );

  const loadAll = useCallback(async () => {
    setLoading(true);
    try {
      const [accList, svList, lnList, cardList, billList] = await Promise.all([
        api.getAccounts(),
        api.getSavings(),
        api.getLoans(),
        api.getCards().catch(() => [] as Card[]),
        api.getBills().catch(() => [] as BillPayment[]),
      ]);
      setAccounts(accList);
      setSavings(svList);
      setLoans(lnList);
      setCards(cardList);
      setBills(billList);

      if (accList.length > 0) {
        const currentId =
          selectedAccountId && accList.some((a) => a.id === selectedAccountId)
            ? selectedAccountId
            : accList[0].id;
        setSelectedAccountId(currentId);
        setFromAcc((prev) => prev || accList[0].account_number);
        setSvAccId((prev) => prev || accList[0].id);
        setLnAccId((prev) => prev || accList[0].id);
        setBillAccId((prev) => prev || accList[0].id);
        await loadEntriesFor(currentId);
      }
    } catch (err) {
      notify('error', err instanceof Error ? err.message : 'Lỗi tải dữ liệu Internet Banking');
    } finally {
      setLoading(false);
    }
  }, [loadEntriesFor, notify, selectedAccountId]);

  useEffect(() => {
    void loadAll();
  }, [loadAll]);

  const primaryAccount =
    accounts.find((a) => a.id === selectedAccountId) ?? accounts[0] ?? null;

  const totalChecking = accounts.reduce((s, a) => s + a.balance, 0);
  const totalSavings = savings
    .filter((s) => s.status === 'ACTIVE')
    .reduce((s, item) => s + item.principal + item.accrued_interest, 0);
  const totalLoans = loans
    .filter((l) => l.status === 'ACTIVE')
    .reduce((s, l) => s + l.outstanding_principal, 0);

  // Live recipient lookup when typing 6+ chars or clicking Lookup
  const doLookup = async (accNumber: string) => {
    const clean = accNumber.trim();
    if (!clean) {
      setLookupInfo(null);
      setLookupErr(null);
      return;
    }
    setLookupLoading(true);
    try {
      const info = await api.lookupAccount(clean);
      setLookupInfo(info);
      setLookupErr(null);
    } catch (err) {
      setLookupInfo(null);
      setLookupErr(err instanceof Error ? err.message : 'Không tìm thấy tài khoản nhận');
    } finally {
      setLookupLoading(false);
    }
  };

  useEffect(() => {
    const clean = toAcc.trim();
    if (clean.length < 5) {
      setLookupInfo(null);
      setLookupErr(null);
      return;
    }
    const timer = setTimeout(() => {
      void doLookup(clean);
    }, 300);
    return () => clearTimeout(timer);
  }, [toAcc]);

  const handleTransferSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    const amt = Number(trAmount);
    if (!amt || amt <= 0) {
      notify('error', 'Số tiền chuyển khoản phải lớn hơn 0.');
      return;
    }
    setTrSubmitting(true);
    const payload = {
      from_account_number: fromAcc.trim(),
      to_account_number: toAcc.trim(),
      amount: amt,
      description: trDesc.trim() || 'Chuyển khoản',
      idempotency_key: idemKey.trim() || newIdempotencyKey('IB'),
    };
    try {
      const res = await api.transfer(payload);
      setLastReceipt({
        payload,
        res,
        recipientName: lookupInfo?.customer_name,
      });
      notify(
        res.idempotent_replay ? 'info' : 'success',
        res.idempotent_replay
          ? `Giao dịch #${res.transfer_id} được phát lại an toàn (Idempotency Replay).`
          : `Chuyển khoản thành công ${formatVND(amt)} tới TK ${payload.to_account_number}.`
      );
      setIdemKey(newIdempotencyKey('IB'));
      await loadAll();
    } catch (err) {
      notify('error', err instanceof Error ? err.message : 'Chuyển khoản thất bại');
    } finally {
      setTrSubmitting(false);
    }
  };

  const handleReplay = async () => {
    if (!lastReceipt) return;
    setTrSubmitting(true);
    try {
      const res = await api.transfer(lastReceipt.payload);
      setLastReceipt({ ...lastReceipt, res });
      notify(
        'info',
        `Idempotency Replay = ${String(res.idempotent_replay)} (Mã GD #${res.transfer_id}). Không trừ tiền 2 lần.`
      );
      await loadAll();
    } catch (err) {
      notify('error', err instanceof Error ? err.message : 'Replay thất bại');
    } finally {
      setTrSubmitting(false);
    }
  };

  const handleOpenSavings = async (e: React.FormEvent) => {
    e.preventDefault();
    const amt = Number(svPrincipal);
    if (!amt || amt <= 0) {
      notify('error', 'Số tiền gửi tiết kiệm phải lớn hơn 0.');
      return;
    }
    setSvSubmitting(true);
    try {
      const created = await api.openSavings({
        source_account_id: Number(svAccId),
        principal: amt,
        term_months: Number(svTerm),
      });
      notify('success', `Đã mở sổ tiết kiệm ${created.deposit_code} (${formatVND(amt)}).`);
      setSvModalOpen(false);
      await loadAll();
    } catch (err) {
      notify('error', err instanceof Error ? err.message : 'Không thể mở sổ tiết kiệm');
    } finally {
      setSvSubmitting(false);
    }
  };

  const handleCloseSavings = async (item: SavingsDeposit) => {
    setSvSubmitting(true);
    try {
      await api.closeSavings(item.id);
      notify(
        'success',
        `Tất toán sổ ${item.deposit_code} thành công! Tiền gốc & lãi đã về tài khoản thanh toán.`
      );
      await loadAll();
    } catch (err) {
      notify('error', err instanceof Error ? err.message : 'Không thể tất toán sổ tiết kiệm');
    } finally {
      setSvSubmitting(false);
    }
  };

  const handleApplyLoan = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!user.customer_id) {
      notify('error', 'Tài khoản người dùng chưa liên kết hồ sơ khách hàng.');
      return;
    }
    setLnSubmitting(true);
    try {
      const created = await api.createLoan({
        customer_id: user.customer_id,
        disbursement_account_id: Number(lnAccId),
        principal: Number(lnPrincipal),
        annual_rate_bps: Number(lnRateBps),
        term_months: Number(lnTerm),
        method: lnMethod,
      });
      notify(
        'success',
        `Đã gửi hồ sơ vay ${created.loan_code} (${formatVND(created.principal)}). Ngân hàng sẽ thẩm định và giải ngân.`
      );
      setLoanModalOpen(false);
      await loadAll();
    } catch (err) {
      notify('error', err instanceof Error ? err.message : 'Không thể đăng ký khoản vay');
    } finally {
      setLnSubmitting(false);
    }
  };

  const openSchedule = async (loan: Loan) => {
    setSchedLoan(loan);
    setSchedule([]);
    setLoadingSched(true);
    try {
      const items = await api.getLoanSchedule(loan.id);
      setSchedule(items);
    } catch (err) {
      notify('error', err instanceof Error ? err.message : 'Không thể tải lịch trả nợ');
    } finally {
      setLoadingSched(false);
    }
  };

  const handleRepay = async (loan: Loan) => {
    setLnSubmitting(true);
    try {
      await api.repayLoan(loan.id, loan.disbursement_account_id);
      notify('success', `Thanh toán kỳ trả nợ khoản vay ${loan.loan_code} thành công!`);
      await loadAll();
      if (schedLoan && schedLoan.id === loan.id) {
        const items = await api.getLoanSchedule(loan.id);
        setSchedule(items);
      }
    } catch (err) {
      notify('error', err instanceof Error ? err.message : 'Thanh toán kỳ vay thất bại');
    } finally {
      setLnSubmitting(false);
    }
  };

  return (
    <div className="ib-shell">
      <header className="ib-header">
        <div className="flex-row" style={{ gap: 10 }}>
          <div className="bo-logo-icon">
            <Landmark size={19} />
          </div>
          <div>
            <div style={{ fontWeight: 800, fontSize: 16 }}>VietCore Internet Banking</div>
            <div className="text-xs text-muted">
              Ngân hàng số dành cho khách hàng cá nhân
            </div>
          </div>
        </div>

        <div className="flex-row">
          <NotificationBell notify={notify} />
          <div style={{ textAlign: 'right' }}>
            <div className="fw-700">{user.full_name}</div>
            <div className="text-xs text-muted">
              {user.branch_name ?? 'Khách hàng cá nhân'} • @{user.username}
            </div>
          </div>
          <button
            type="button"
            className="btn btn-secondary btn-sm"
            onClick={() => setSecurityOpen(true)}
          >
            <KeyRound size={14} /> Bảo mật / OTP
          </button>
          <button type="button" className="btn btn-secondary btn-sm" onClick={onLogout}>
            <LogOut size={14} /> Đăng xuất
          </button>
        </div>
      </header>

      <nav className="ib-nav-bar" aria-label="Menu khách hàng">
        <button
          type="button"
          className={`ib-tab ${activeTab === 'home' ? 'active' : ''}`}
          onClick={() => setActiveTab('home')}
        >
          <Home size={16} /> Trang chủ / Tài khoản của tôi
        </button>
        <button
          type="button"
          className={`ib-tab ${activeTab === 'transfer' ? 'active' : ''}`}
          onClick={() => setActiveTab('transfer')}
        >
          <ArrowLeftRight size={16} /> Chuyển khoản
        </button>
        <button
          type="button"
          className={`ib-tab ${activeTab === 'savings' ? 'active' : ''}`}
          onClick={() => setActiveTab('savings')}
        >
          <PiggyBank size={16} /> Tiết kiệm của tôi
        </button>
        <button
          type="button"
          className={`ib-tab ${activeTab === 'loans' ? 'active' : ''}`}
          onClick={() => setActiveTab('loans')}
        >
          <Landmark size={16} /> Khoản vay của tôi
        </button>
        <button
          type="button"
          className={`ib-tab ${activeTab === 'cards' ? 'active' : ''}`}
          onClick={() => setActiveTab('cards')}
        >
          <CreditCard size={16} /> Thẻ của tôi
        </button>
        <button
          type="button"
          className={`ib-tab ${activeTab === 'bills' ? 'active' : ''}`}
          onClick={() => setActiveTab('bills')}
        >
          <Receipt size={16} /> Thanh toán hóa đơn
        </button>
      </nav>

      <main className="ib-container">
        {/* HOME TAB */}
        {activeTab === 'home' && (
          <div>
            {primaryAccount && (
              <div className="ib-hero">
                <div>
                  <div style={{ fontSize: 13, color: '#cbd5e1', marginBottom: 4 }}>
                    Tài khoản thanh toán • Số TK{' '}
                    <strong className="mono" style={{ color: '#fff' }}>
                      {primaryAccount.account_number}
                    </strong>{' '}
                    <span
                      className="badge"
                      style={{
                        background: 'rgba(255,255,255,0.2)',
                        color: '#ffffff',
                        marginLeft: 4,
                      }}
                    >
                      {primaryAccount.currency ?? 'VND'}
                    </span>{' '}
                    • {primaryAccount.branch_name}
                  </div>
                  <div className="ib-hero-amount">
                    {formatMoney(primaryAccount.balance, primaryAccount.currency)}
                  </div>
                  <div className="ib-hero-words">Bằng chữ: {primaryAccount.balance_words}</div>
                </div>

                <div className="flex-row">
                  <button
                    type="button"
                    className="btn"
                    style={{ background: '#ffffff', color: '#0b3b60' }}
                    onClick={() => setActiveTab('transfer')}
                  >
                    <Send size={15} /> Chuyển khoản ngay
                  </button>
                  <button
                    type="button"
                    className="btn"
                    style={{ background: 'rgba(255,255,255,0.16)', color: '#ffffff', borderColor: 'rgba(255,255,255,0.35)' }}
                    onClick={() => setActiveTab('savings')}
                  >
                    <PiggyBank size={15} /> Gửi tiết kiệm
                  </button>
                </div>
              </div>
            )}

            <div className="kpi-grid">
              <div className="kpi-card">
                <div className="kpi-label">Tổng số dư thanh toán</div>
                <div className="kpi-value" style={{ color: '#0f766e' }}>
                  {formatVND(totalChecking)}
                </div>
                <div className="kpi-sub">{accounts.length} tài khoản thanh toán</div>
              </div>
              <div className="kpi-card">
                <div className="kpi-label">Tiết kiệm có kỳ hạn (gốc + lãi)</div>
                <div className="kpi-value" style={{ color: '#1d4ed8' }}>
                  {formatVND(totalSavings)}
                </div>
                <div className="kpi-sub">
                  {savings.filter((s) => s.status === 'ACTIVE').length} sổ đang hoạt động
                </div>
              </div>
              <div className="kpi-card">
                <div className="kpi-label">Dư nợ vay hiện tại</div>
                <div className="kpi-value" style={{ color: '#7c3aed' }}>
                  {formatVND(totalLoans)}
                </div>
                <div className="kpi-sub">
                  {loans.filter((l) => l.status === 'ACTIVE').length} khoản vay đang trả
                </div>
              </div>
            </div>

            <div className="card">
              <div className="card-header">
                <h2 className="card-title flex-row">
                  <FileText size={18} color="#0f766e" />
                  Sao kê giao dịch gần đây
                </h2>
                <div className="flex-row">
                  {accounts.length > 1 && (
                    <select
                      className="select"
                      style={{ width: 220 }}
                      value={selectedAccountId}
                      onChange={(e) => {
                        const id = Number(e.target.value);
                        setSelectedAccountId(id);
                        void loadEntriesFor(id);
                      }}
                    >
                      {accounts.map((a) => (
                        <option key={a.id} value={a.id}>
                          TK {a.account_number} ({formatVND(a.balance)})
                        </option>
                      ))}
                    </select>
                  )}
                  {primaryAccount && (
                    <button
                      type="button"
                      className="btn btn-secondary btn-sm"
                      onClick={() =>
                        void downloadAccountEntriesCsv(
                          primaryAccount.id,
                          primaryAccount.account_number
                        ).catch((err) =>
                          notify('error', err instanceof Error ? err.message : 'Lỗi xuất CSV')
                        )
                      }
                    >
                      <Download size={14} /> Xuất CSV
                    </button>
                  )}
                  <button
                    type="button"
                    className="btn btn-secondary btn-sm"
                    onClick={() => void loadAll()}
                  >
                    <RefreshCw size={14} /> Làm mới
                  </button>
                </div>
              </div>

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
                        <td className="text-right num fw-700">{formatVND(en.amount)}</td>
                        <td className="text-xs text-muted">{en.amount_words}</td>
                        <td className="text-right num">{formatVND(en.balance_after)}</td>
                        <td>{en.description}</td>
                      </tr>
                    ))}
                    {!loading && entries.length === 0 && (
                      <tr>
                        <td colSpan={6} className="text-muted" style={{ textAlign: 'center', padding: 20 }}>
                          Chưa có giao dịch nào phát sinh.
                        </td>
                      </tr>
                    )}
                  </tbody>
                </table>
              </div>
            </div>
          </div>
        )}

        {/* TRANSFER TAB */}
        {activeTab === 'transfer' && (
          <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(320px, 1fr))', gap: 18 }}>
            <div className="card">
              <div className="card-header">
                <h2 className="card-title flex-row">
                  <ArrowLeftRight size={18} color="#0f766e" />
                  Chuyển khoản nhanh 24/7
                </h2>
              </div>

              <form onSubmit={handleTransferSubmit}>
                <div className="field">
                  <label htmlFor="ib-from">Tài khoản nguồn</label>
                  <select
                    id="ib-from"
                    className="select"
                    value={fromAcc}
                    onChange={(e) => setFromAcc(e.target.value)}
                  >
                    {accounts.map((a) => (
                      <option key={a.id} value={a.account_number}>
                        {a.account_number} — Số dư: {formatVND(a.balance)}
                      </option>
                    ))}
                  </select>
                </div>

                <div className="field">
                  <label htmlFor="ib-to">Số tài khoản người nhận</label>
                  <div className="flex-row" style={{ flexWrap: 'nowrap' }}>
                    <input
                      id="ib-to"
                      className="input mono"
                      placeholder="Ví dụ: 100002"
                      value={toAcc}
                      onChange={(e) => setToAcc(e.target.value)}
                      required
                    />
                    <button
                      type="button"
                      className="btn btn-secondary"
                      onClick={() => void doLookup(toAcc)}
                      disabled={lookupLoading}
                    >
                      <Search size={14} /> Kiểm tra
                    </button>
                  </div>
                  {lookupInfo && (
                    <div className="alert alert-success" style={{ marginTop: 8, marginBottom: 0 }}>
                      <CheckCircle2 size={17} />
                      <div>
                        Người nhận: <strong>{lookupInfo.customer_name}</strong>
                        <div className="text-xs">
                          {lookupInfo.branch_name} • Trạng thái: {lookupInfo.status}
                        </div>
                      </div>
                    </div>
                  )}
                  {lookupErr && (
                    <div className="alert alert-danger" style={{ marginTop: 8, marginBottom: 0 }}>
                      <span>{lookupErr}</span>
                    </div>
                  )}
                </div>

                <div className="field">
                  <label htmlFor="ib-amount">Số tiền chuyển (VND)</label>
                  <input
                    id="ib-amount"
                    className="input num"
                    type="number"
                    min={1000}
                    step={1000}
                    placeholder="Ví dụ: 1000000"
                    value={trAmount}
                    onChange={(e) => setTrAmount(e.target.value)}
                    required
                  />
                </div>

                <div className="field">
                  <label htmlFor="ib-desc">Nội dung chuyển khoản</label>
                  <input
                    id="ib-desc"
                    className="input"
                    value={trDesc}
                    onChange={(e) => setTrDesc(e.target.value)}
                  />
                </div>

                <div className="field">
                  <label htmlFor="ib-idem">Mã chống trùng lặp (Idempotency Key)</label>
                  <input
                    id="ib-idem"
                    className="input mono text-xs"
                    value={idemKey}
                    onChange={(e) => setIdemKey(e.target.value)}
                    required
                  />
                </div>

                <button
                  type="submit"
                  className="btn btn-primary btn-lg"
                  style={{ width: '100%' }}
                  disabled={trSubmitting || !fromAcc}
                >
                  <Send size={16} />
                  {trSubmitting ? 'Đang chuyển khoản...' : 'Xác nhận chuyển khoản'}
                </button>
              </form>
            </div>

            <div className="card">
              <div className="card-header">
                <h3 className="card-title">Biên lai giao dịch &amp; An toàn Idempotency</h3>
              </div>

              {lastReceipt ? (
                <div>
                  <div className="alert alert-success">
                    <CheckCircle2 size={18} />
                    <div>
                      <strong>Giao dịch thành công #{lastReceipt.res.transfer_id}</strong>
                      <div className="text-xs">
                        <code>idempotent_replay: {String(lastReceipt.res.idempotent_replay)}</code>
                      </div>
                    </div>
                  </div>

                  <div style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
                    <div className="flex-between">
                      <span className="text-muted">Từ tài khoản:</span>
                      <strong className="mono">{lastReceipt.payload.from_account_number}</strong>
                    </div>
                    <div className="flex-between">
                      <span className="text-muted">Đến tài khoản:</span>
                      <strong className="mono">
                        {lastReceipt.payload.to_account_number}
                        {lastReceipt.recipientName ? ` (${lastReceipt.recipientName})` : ''}
                      </strong>
                    </div>
                    <div className="flex-between">
                      <span className="text-muted">Số tiền:</span>
                      <strong className="num" style={{ color: '#0f766e', fontSize: 16 }}>
                        {formatVND(lastReceipt.payload.amount)}
                      </strong>
                    </div>
                    {(lastReceipt.res.fee ?? 0) > 0 && (
                      <div className="flex-between">
                        <span className="text-muted">Phí chuyển khoản:</span>
                        <strong className="num" style={{ color: '#b45309' }}>
                          {formatVND(lastReceipt.res.fee)}
                        </strong>
                      </div>
                    )}
                    <div className="flex-between">
                      <span className="text-muted">Số dư nguồn sau GD:</span>
                      <strong className="num">{formatVND(lastReceipt.res.from_balance)}</strong>
                    </div>
                    <div className="flex-between">
                      <span className="text-muted">Nội dung:</span>
                      <span>{lastReceipt.payload.description}</span>
                    </div>
                  </div>

                  <div className="divider" />

                  <button
                    type="button"
                    className="btn btn-secondary"
                    style={{ width: '100%' }}
                    onClick={() => void handleReplay()}
                    disabled={trSubmitting}
                  >
                    <CopyCheck size={15} /> Gửi lại cùng Idempotency Key (Kiểm thử không trừ 2 lần)
                  </button>
                </div>
              ) : (
                <div className="text-muted">
                  <p>
                    Nhập số tài khoản người nhận (ví dụ <code className="mono">100002</code> của Trần Thị Bình hoặc <code className="mono">100001</code> của Nguyễn Văn An) để tra cứu tự động tên chủ tài khoản trước khi chuyển.
                  </p>
                  <p className="text-sm">
                    Mọi giao dịch đều gắn <code className="mono">idempotency_key</code> duy nhất để chống trừ tiền trùng lặp khi mạng chập chờn.
                  </p>
                </div>
              )}
            </div>
          </div>
        )}

        {/* SAVINGS TAB */}
        {activeTab === 'savings' && (
          <div className="card">
            <div className="card-header">
              <h2 className="card-title flex-row">
                <PiggyBank size={18} color="#0f766e" />
                Tiết kiệm của tôi ({savings.length})
              </h2>
              <button
                type="button"
                className="btn btn-primary btn-sm"
                onClick={() => setSvModalOpen(true)}
                disabled={accounts.length === 0}
              >
                <Plus size={14} /> Mở sổ tiết kiệm mới
              </button>
            </div>

            <div className="table-wrap">
              <table>
                <thead>
                  <tr>
                    <th>Mã sổ</th>
                    <th>TK nguồn</th>
                    <th className="text-right">Gốc gửi</th>
                    <th>Kỳ hạn / Lãi suất</th>
                    <th className="text-right">Lãi đã dự thu</th>
                    <th>Ngày gửi / Đáo hạn</th>
                    <th>Trạng thái</th>
                    <th className="text-right">Thao tác</th>
                  </tr>
                </thead>
                <tbody>
                  {savings.map((s) => (
                    <tr key={s.id}>
                      <td className="mono fw-700">{s.deposit_code}</td>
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
                            disabled={svSubmitting}
                            onClick={() => void handleCloseSavings(s)}
                          >
                            <XCircle size={14} /> Tất toán
                          </button>
                        ) : (
                          <span className="text-xs text-muted">Đã tất toán</span>
                        )}
                      </td>
                    </tr>
                  ))}
                  {!loading && savings.length === 0 && (
                    <tr>
                      <td colSpan={8} className="text-muted" style={{ textAlign: 'center', padding: 20 }}>
                        Bạn chưa có sổ tiết kiệm nào.
                      </td>
                    </tr>
                  )}
                </tbody>
              </table>
            </div>
          </div>
        )}

        {/* LOANS TAB */}
        {activeTab === 'loans' && (
          <div className="card">
            <div className="card-header">
              <h2 className="card-title flex-row">
                <Landmark size={18} color="#7c3aed" />
                Khoản vay của tôi ({loans.length})
              </h2>
              <button
                type="button"
                className="btn btn-primary btn-sm"
                onClick={() => setLoanModalOpen(true)}
                disabled={accounts.length === 0}
              >
                <Plus size={14} /> Đăng ký vay vốn
              </button>
            </div>

            <div className="table-wrap">
              <table>
                <thead>
                  <tr>
                    <th>Mã khoản vay</th>
                    <th>TK nhận / trả nợ</th>
                    <th className="text-right">Số tiền vay</th>
                    <th className="text-right">Dư nợ còn lại</th>
                    <th>Lãi suất / Kỳ hạn</th>
                    <th>Phương thức</th>
                    <th>Trạng thái</th>
                    <th className="text-right">Thao tác</th>
                  </tr>
                </thead>
                <tbody>
                  {loans.map((loan) => (
                    <tr key={loan.id}>
                      <td className="mono fw-700">{loan.loan_code}</td>
                      <td className="mono">{loan.disbursement_account_number}</td>
                      <td className="text-right num fw-600">{formatVND(loan.principal)}</td>
                      <td className="text-right num fw-700" style={{ color: '#7c3aed' }}>
                        {formatVND(loan.outstanding_principal)}
                      </td>
                      <td>
                        <div>{formatBps(loan.annual_rate_bps)}/năm</div>
                        <div className="text-xs text-muted">{loan.term_months} tháng</div>
                      </td>
                      <td>
                        <span className="badge badge-neutral">
                          {loan.method === 'FLAT' ? 'Lãi phẳng' : 'Dư nợ giảm dần'}
                        </span>
                      </td>
                      <td>
                        <span className={statusBadgeClass(loan.status)}>
                          {loanStatusLabel(loan.status)}
                        </span>
                      </td>
                      <td className="text-right">
                        <div className="flex-row" style={{ justifyContent: 'flex-end' }}>
                          {(loan.status === 'ACTIVE' || loan.status === 'PAID_OFF') && (
                            <button
                              type="button"
                              className="btn btn-secondary btn-sm"
                              onClick={() => void openSchedule(loan)}
                            >
                              <CalendarClock size={14} /> Lịch trả nợ
                            </button>
                          )}
                          {loan.status === 'ACTIVE' && (
                            <button
                              type="button"
                              className="btn btn-primary btn-sm"
                              disabled={lnSubmitting}
                              onClick={() => void handleRepay(loan)}
                            >
                              <CreditCard size={14} /> Trả kỳ tiếp theo
                            </button>
                          )}
                        </div>
                      </td>
                    </tr>
                  ))}
                  {!loading && loans.length === 0 && (
                    <tr>
                      <td colSpan={8} className="text-muted" style={{ textAlign: 'center', padding: 20 }}>
                        Bạn chưa có khoản vay nào.
                      </td>
                    </tr>
                  )}
                </tbody>
              </table>
            </div>
          </div>
        )}

        {/* CARDS TAB */}
        {activeTab === 'cards' && (
          <div style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
            <div className="card">
              <div className="card-header">
                <h2 className="card-title flex-row">
                  <CreditCard size={18} color="#0f766e" />
                  Thẻ của tôi ({cards.length})
                </h2>
                {primaryAccount && (
                  <div className="flex-row">
                    <select
                      className="select"
                      style={{ width: 150 }}
                      value={issueCardType}
                      onChange={(e) => setIssueCardType(e.target.value as 'DEBIT' | 'CREDIT')}
                    >
                      <option value="DEBIT">Thẻ Ghi nợ (DEBIT)</option>
                      <option value="CREDIT">Thẻ Tín dụng (CREDIT)</option>
                    </select>
                    {issueCardType === 'CREDIT' && (
                      <input
                        className="input num"
                        style={{ width: 135 }}
                        type="number"
                        min={1000000}
                        step={1000000}
                        value={issueCardLimit}
                        onChange={(e) => setIssueCardLimit(e.target.value)}
                      />
                    )}
                    <button
                      type="button"
                      className="btn btn-primary btn-sm"
                      disabled={cardBusy}
                      onClick={async () => {
                        setCardBusy(true);
                        try {
                          const c = await api.issueCard({
                            account_id: primaryAccount.id,
                            card_type: issueCardType,
                            credit_limit: issueCardType === 'CREDIT' ? Number(issueCardLimit) : 0,
                          });
                          notify('success', `Đã phát hành thẻ ${c.card_number}.`);
                          await loadAll();
                        } catch (err) {
                          notify('error', err instanceof Error ? err.message : 'Không thể phát hành thẻ');
                        } finally {
                          setCardBusy(false);
                        }
                      }}
                    >
                      <Plus size={14} /> Mở thẻ mới
                    </button>
                  </div>
                )}
              </div>

              <div className="table-wrap">
                <table>
                  <thead>
                    <tr>
                      <th>Số thẻ</th>
                      <th>Loại thẻ</th>
                      <th>TK liên kết</th>
                      <th className="text-right">Hạn mức</th>
                      <th className="text-right">Đã chi tiêu</th>
                      <th>Trạng thái</th>
                      <th className="text-right">Thao tác</th>
                    </tr>
                  </thead>
                  <tbody>
                    {cards.map((c) => (
                      <tr key={c.id}>
                        <td className="mono fw-700">{c.card_number}</td>
                        <td>
                          <span className={`badge ${c.card_type === 'CREDIT' ? 'badge-info' : 'badge-neutral'}`}>
                            {c.card_type}
                          </span>
                        </td>
                        <td className="mono">{c.account_number}</td>
                        <td className="text-right num">
                          {c.card_type === 'CREDIT' ? formatVND(c.credit_limit) : 'Theo số dư'}
                        </td>
                        <td className="text-right num fw-700">{formatVND(c.credit_used)}</td>
                        <td>
                          <span className={statusBadgeClass(c.status)}>{c.status}</span>
                        </td>
                        <td className="text-right">
                          <div className="flex-row" style={{ justifyContent: 'flex-end' }}>
                            <button
                              type="button"
                              className="btn btn-primary btn-sm"
                              disabled={c.status !== 'ACTIVE'}
                              onClick={() => setSpendTarget(c)}
                            >
                              <ShoppingBag size={13} /> Chi tiêu
                            </button>
                            <button
                              type="button"
                              className="btn btn-secondary btn-sm"
                              onClick={async () => {
                                setTxCard(c);
                                try {
                                  const txs = await api.getCardTransactions(c.id);
                                  setCardTxs(txs);
                                } catch {
                                  setCardTxs([]);
                                }
                              }}
                            >
                              Lịch sử
                            </button>
                            <button
                              type="button"
                              className="btn btn-secondary btn-sm"
                              onClick={async () => {
                                try {
                                  await api.updateCardStatus(
                                    c.id,
                                    c.status === 'ACTIVE' ? 'LOCKED' : 'ACTIVE'
                                  );
                                  notify('success', 'Đã cập nhật trạng thái thẻ.');
                                  await loadAll();
                                } catch (err) {
                                  notify('error', err instanceof Error ? err.message : 'Lỗi khóa/mở thẻ');
                                }
                              }}
                            >
                              {c.status === 'ACTIVE' ? (
                                <>
                                  <Lock size={13} /> Khóa
                                </>
                              ) : (
                                <>
                                  <Unlock size={13} /> Mở khóa
                                </>
                              )}
                            </button>
                          </div>
                        </td>
                      </tr>
                    ))}
                    {cards.length === 0 && (
                      <tr>
                        <td colSpan={7} className="text-muted" style={{ textAlign: 'center', padding: 20 }}>
                          Bạn chưa có thẻ nào. Hãy nhấn &ldquo;Mở thẻ mới&rdquo; để phát hành thẻ.
                        </td>
                      </tr>
                    )}
                  </tbody>
                </table>
              </div>
            </div>
          </div>
        )}

        {/* BILLS TAB */}
        {activeTab === 'bills' && (
          <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(320px, 1fr))', gap: 18 }}>
            <div className="card">
              <div className="card-header">
                <h2 className="card-title flex-row">
                  <Receipt size={18} color="#0f766e" />
                  Thanh toán hóa đơn
                </h2>
              </div>
              <form
                onSubmit={async (e) => {
                  e.preventDefault();
                  setBillBusy(true);
                  try {
                    const paid = await api.payBill({
                      account_id: Number(billAccId),
                      provider: billProvider,
                      bill_code: billCode.trim(),
                      amount: Number(billAmt),
                    });
                    notify('success', `Đã thanh toán ${paid.provider} (${formatVND(paid.amount)}).`);
                    await loadAll();
                  } catch (err) {
                    notify('error', err instanceof Error ? err.message : 'Thanh toán thất bại');
                  } finally {
                    setBillBusy(false);
                  }
                }}
              >
                <div className="field">
                  <label htmlFor="ib-bp-acc">Tài khoản thanh toán</label>
                  <select
                    id="ib-bp-acc"
                    className="select"
                    value={billAccId}
                    onChange={(e) => setBillAccId(Number(e.target.value))}
                  >
                    {accounts.map((a) => (
                      <option key={a.id} value={a.id}>
                        {a.account_number} ({formatMoney(a.balance, a.currency)})
                      </option>
                    ))}
                  </select>
                </div>
                <div className="field">
                  <label htmlFor="ib-bp-prov">Dịch vụ</label>
                  <select
                    id="ib-bp-prov"
                    className="select"
                    value={billProvider}
                    onChange={(e) => setBillProvider(e.target.value)}
                  >
                    <option value="Điện EVN">Điện EVN</option>
                    <option value="Nước sạch">Nước sạch</option>
                    <option value="Internet FPT">Internet FPT</option>
                  </select>
                </div>
                <div className="field">
                  <label htmlFor="ib-bp-code">Mã hóa đơn</label>
                  <input
                    id="ib-bp-code"
                    className="input mono"
                    value={billCode}
                    onChange={(e) => setBillCode(e.target.value)}
                    required
                  />
                </div>
                <div className="field">
                  <label htmlFor="ib-bp-amt">Số tiền (VND)</label>
                  <input
                    id="ib-bp-amt"
                    className="input num"
                    type="number"
                    min={1000}
                    step={1000}
                    value={billAmt}
                    onChange={(e) => setBillAmt(e.target.value)}
                    required
                  />
                </div>
                <button type="submit" className="btn btn-primary" disabled={billBusy || accounts.length === 0}>
                  <Receipt size={15} /> {billBusy ? 'Đang thanh toán...' : 'Thanh toán hóa đơn'}
                </button>
              </form>
            </div>

            <div className="card">
              <div className="card-header">
                <h3 className="card-title">Lịch sử hóa đơn đã thanh toán ({bills.length})</h3>
              </div>
              <div className="table-wrap">
                <table>
                  <thead>
                    <tr>
                      <th>Nhà cung cấp</th>
                      <th>Mã HĐ</th>
                      <th className="text-right">Số tiền</th>
                      <th>Thời gian</th>
                    </tr>
                  </thead>
                  <tbody>
                    {bills.map((b) => (
                      <tr key={b.id}>
                        <td className="fw-600">{b.provider}</td>
                        <td className="mono text-xs">{b.bill_code}</td>
                        <td className="text-right num fw-700">{formatVND(b.amount)}</td>
                        <td className="text-xs text-muted">{formatDateTime(b.created_at)}</td>
                      </tr>
                    ))}
                    {bills.length === 0 && (
                      <tr>
                        <td colSpan={4} className="text-muted" style={{ textAlign: 'center', padding: 18 }}>
                          Chưa có hóa đơn nào.
                        </td>
                      </tr>
                    )}
                  </tbody>
                </table>
              </div>
            </div>
          </div>
        )}
      </main>

      {/* Open Savings Modal */}
      <Modal
        open={svModalOpen}
        title="Mở sổ tiết kiệm trực tuyến"
        onClose={() => setSvModalOpen(false)}
      >
        <form onSubmit={handleOpenSavings}>
          <div className="field">
            <label htmlFor="ib-sv-acc">Trích tiền từ tài khoản</label>
            <select
              id="ib-sv-acc"
              className="select"
              value={svAccId}
              onChange={(e) => setSvAccId(Number(e.target.value))}
            >
              {accounts.map((a) => (
                <option key={a.id} value={a.id}>
                  {a.account_number} — Số dư: {formatVND(a.balance)}
                </option>
              ))}
            </select>
          </div>
          <div className="form-grid">
            <div className="field">
              <label htmlFor="ib-sv-amt">Số tiền gửi (VND)</label>
              <input
                id="ib-sv-amt"
                className="input num"
                type="number"
                min={100000}
                step={100000}
                value={svPrincipal}
                onChange={(e) => setSvPrincipal(e.target.value)}
                required
              />
            </div>
            <div className="field">
              <label htmlFor="ib-sv-term">Kỳ hạn</label>
              <select
                id="ib-sv-term"
                className="select"
                value={svTerm}
                onChange={(e) => setSvTerm(Number(e.target.value))}
              >
                <option value={3}>3 tháng — {formatBps(TERM_RATE_MAP[3])}/năm</option>
                <option value={6}>6 tháng — {formatBps(TERM_RATE_MAP[6])}/năm</option>
                <option value={12}>12 tháng — {formatBps(TERM_RATE_MAP[12])}/năm</option>
              </select>
            </div>
          </div>
          <div className="flex-row" style={{ justifyContent: 'flex-end', marginTop: 14 }}>
            <button type="button" className="btn btn-secondary" onClick={() => setSvModalOpen(false)}>
              Hủy
            </button>
            <button type="submit" className="btn btn-primary" disabled={svSubmitting}>
              {svSubmitting ? 'Đang mở sổ...' : 'Xác nhận mở sổ'}
            </button>
          </div>
        </form>
      </Modal>

      {/* Apply Loan Modal */}
      <Modal
        open={loanModalOpen}
        title="Đăng ký khoản vay trực tuyến"
        onClose={() => setLoanModalOpen(false)}
      >
        <form onSubmit={handleApplyLoan}>
          <div className="form-grid">
            <div className="field">
              <label htmlFor="ib-ln-acc">Tài khoản nhận giải ngân</label>
              <select
                id="ib-ln-acc"
                className="select"
                value={lnAccId}
                onChange={(e) => setLnAccId(Number(e.target.value))}
              >
                {accounts.map((a) => (
                  <option key={a.id} value={a.id}>
                    {a.account_number}
                  </option>
                ))}
              </select>
            </div>
            <div className="field">
              <label htmlFor="ib-ln-amt">Số tiền cần vay (VND)</label>
              <input
                id="ib-ln-amt"
                className="input num"
                type="number"
                min={1000000}
                step={500000}
                value={lnPrincipal}
                onChange={(e) => setLnPrincipal(e.target.value)}
                required
              />
            </div>
            <div className="field">
              <label htmlFor="ib-ln-term">Kỳ hạn (tháng)</label>
              <input
                id="ib-ln-term"
                className="input num"
                type="number"
                min={1}
                max={60}
                value={lnTerm}
                onChange={(e) => setLnTerm(e.target.value)}
                required
              />
            </div>
            <div className="field">
              <label htmlFor="ib-ln-rate">Lãi suất đề xuất (bps, 1200 = 12%)</label>
              <input
                id="ib-ln-rate"
                className="input num"
                type="number"
                min={100}
                step={50}
                value={lnRateBps}
                onChange={(e) => setLnRateBps(e.target.value)}
                required
              />
            </div>
            <div className="field">
              <label htmlFor="ib-ln-method">Phương thức tính lãi</label>
              <select
                id="ib-ln-method"
                className="select"
                value={lnMethod}
                onChange={(e) => setLnMethod(e.target.value as LoanMethod)}
              >
                <option value="DECLINING">Dư nợ giảm dần (DECLINING)</option>
                <option value="FLAT">Lãi phẳng (FLAT)</option>
              </select>
            </div>
          </div>
          <div className="flex-row" style={{ justifyContent: 'flex-end', marginTop: 14 }}>
            <button
              type="button"
              className="btn btn-secondary"
              onClick={() => setLoanModalOpen(false)}
            >
              Hủy
            </button>
            <button type="submit" className="btn btn-primary" disabled={lnSubmitting}>
              {lnSubmitting ? 'Đang gửi hồ sơ...' : 'Gửi đăng ký vay'}
            </button>
          </div>
        </form>
      </Modal>

      {/* Loan Schedule Modal */}
      <Modal
        open={Boolean(schedLoan)}
        title={`Lịch trả nợ — ${schedLoan?.loan_code ?? ''}`}
        onClose={() => setSchedLoan(null)}
        size="lg"
      >
        {schedLoan && (
          <div>
            {loadingSched ? (
              <p className="text-muted">Đang tải lịch trả nợ...</p>
            ) : (
              <div className="table-wrap">
                <table>
                  <thead>
                    <tr>
                      <th>Kỳ</th>
                      <th>Ngày đến hạn</th>
                      <th className="text-right">Gốc</th>
                      <th className="text-right">Lãi</th>
                      <th className="text-right">Phạt</th>
                      <th className="text-right">Tổng kỳ</th>
                      <th>Trạng thái</th>
                    </tr>
                  </thead>
                  <tbody>
                    {schedule.map((item) => (
                      <tr key={item.id}>
                        <td className="mono fw-700">#{item.installment_no}</td>
                        <td>{formatDateTime(item.due_date)}</td>
                        <td className="text-right num">{formatVND(item.principal_due)}</td>
                        <td className="text-right num">{formatVND(item.interest_due)}</td>
                        <td className="text-right num">{formatVND(item.penalty_due)}</td>
                        <td className="text-right num fw-600">
                          {formatVND(item.principal_due + item.interest_due + item.penalty_due)}
                        </td>
                        <td>
                          <span className={statusBadgeClass(item.status)}>{item.status}</span>
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </div>
        )}
      </Modal>

      <SecurityModal
        open={securityOpen}
        onClose={() => setSecurityOpen(false)}
        user={user}
        notify={notify}
      />

      <Modal
        open={Boolean(spendTarget)}
        title={`Chi tiêu thẻ ${spendTarget?.card_number ?? ''}`}
        onClose={() => setSpendTarget(null)}
      >
        {spendTarget && (
          <form
            onSubmit={async (e) => {
              e.preventDefault();
              setCardBusy(true);
              try {
                await api.spendCard(spendTarget.id, {
                  amount: Number(spendAmt),
                  merchant: spendMerch.trim() || 'POS',
                });
                notify('success', `Thanh toán thẻ ${formatVND(Number(spendAmt))} thành công.`);
                setSpendTarget(null);
                await loadAll();
              } catch (err) {
                notify('error', err instanceof Error ? err.message : 'Chi tiêu thẻ thất bại');
              } finally {
                setCardBusy(false);
              }
            }}
          >
            <div className="field">
              <label htmlFor="ib-sp-merch">Cửa hàng / Merchant</label>
              <input
                id="ib-sp-merch"
                className="input"
                value={spendMerch}
                onChange={(e) => setSpendMerch(e.target.value)}
                required
              />
            </div>
            <div className="field">
              <label htmlFor="ib-sp-amt">Số tiền (VND)</label>
              <input
                id="ib-sp-amt"
                className="input num"
                type="number"
                min={1000}
                step={1000}
                value={spendAmt}
                onChange={(e) => setSpendAmt(e.target.value)}
                required
              />
            </div>
            <div className="flex-row" style={{ justifyContent: 'flex-end', marginTop: 14 }}>
              <button type="button" className="btn btn-secondary" onClick={() => setSpendTarget(null)}>
                Hủy
              </button>
              <button type="submit" className="btn btn-primary" disabled={cardBusy}>
                Xác nhận thanh toán
              </button>
            </div>
          </form>
        )}
      </Modal>

      <Modal
        open={Boolean(txCard)}
        title={`Lịch sử giao dịch thẻ ${txCard?.card_number ?? ''}`}
        onClose={() => setTxCard(null)}
      >
        <div className="table-wrap">
          <table>
            <thead>
              <tr>
                <th>Merchant</th>
                <th className="text-right">Số tiền</th>
                <th>Thời gian</th>
              </tr>
            </thead>
            <tbody>
              {cardTxs.map((tx) => (
                <tr key={tx.id}>
                  <td className="fw-600">{tx.merchant}</td>
                  <td className="text-right num fw-700">{formatVND(tx.amount)}</td>
                  <td className="text-xs text-muted">{formatDateTime(tx.created_at)}</td>
                </tr>
              ))}
              {cardTxs.length === 0 && (
                <tr>
                  <td colSpan={3} className="text-muted" style={{ textAlign: 'center', padding: 16 }}>
                    Chưa có giao dịch nào.
                  </td>
                </tr>
              )}
            </tbody>
          </table>
        </div>
      </Modal>
    </div>
  );
};
