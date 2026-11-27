import React, { useEffect, useState } from 'react';
import {
  CalendarClock,
  CreditCard,
  Landmark,
  Plus,
  RefreshCw,
  Send,
} from 'lucide-react';
import { api } from '../../api';
import type {
  Account,
  Customer,
  Loan,
  LoanMethod,
  LoanScheduleItem,
  NplSummary,
  User,
} from '../../types';
import {
  formatBps,
  formatDateTime,
  formatVND,
  loanStatusLabel,
  statusBadgeClass,
} from '../../utils/format';
import { Modal } from '../Modal';
import type { ToastKind } from '../Toast';

interface LoansTabProps {
  user: User;
  notify: (kind: ToastKind, msg: string) => void;
  onDataChanged: () => void;
}

export const LoansTab: React.FC<LoansTabProps> = ({ user, notify, onDataChanged }) => {
  const [loans, setLoans] = useState<Loan[]>([]);
  const [customers, setCustomers] = useState<Customer[]>([]);
  const [accounts, setAccounts] = useState<Account[]>([]);
  const [nplSummary, setNplSummary] = useState<NplSummary | null>(null);
  const [loading, setLoading] = useState(true);

  // Create loan modal
  const [createOpen, setCreateOpen] = useState(false);
  const [customerId, setCustomerId] = useState<number>(0);
  const [accountId, setAccountId] = useState<number>(0);
  const [principal, setPrincipal] = useState('30000000');
  const [rateBps, setRateBps] = useState('1200');
  const [termMonths, setTermMonths] = useState('6');
  const [method, setMethod] = useState<LoanMethod>('DECLINING');
  const [submitting, setSubmitting] = useState(false);

  // Schedule modal
  const [schedLoan, setSchedLoan] = useState<Loan | null>(null);
  const [schedule, setSchedule] = useState<LoanScheduleItem[]>([]);
  const [loadingSched, setLoadingSched] = useState(false);

  const loadAll = async () => {
    setLoading(true);
    try {
      const [ln, cu, ac, npl] = await Promise.all([
        api.getLoans(),
        api.getCustomers(),
        api.getAccounts(),
        api.getNplSummary().catch(() => null),
      ]);
      setLoans(ln);
      setCustomers(cu);
      setAccounts(ac);
      setNplSummary(npl);
      if (cu.length > 0 && !customerId) {
        const firstCu = cu[0];
        setCustomerId(firstCu.id);
        const matchingAcc = ac.find((a) => a.customer_id === firstCu.id) ?? ac[0];
        if (matchingAcc) setAccountId(matchingAcc.id);
      }
    } catch (err) {
      notify('error', err instanceof Error ? err.message : 'Lỗi tải danh sách khoản vay');
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    void loadAll();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const handleCustomerChange = (cid: number) => {
    setCustomerId(cid);
    const matchingAcc = accounts.find((a) => a.customer_id === cid);
    if (matchingAcc) {
      setAccountId(matchingAcc.id);
    }
  };

  const handleCreateLoan = async (e: React.FormEvent) => {
    e.preventDefault();
    const p = Number(principal);
    const r = Number(rateBps);
    const t = Number(termMonths);
    if (!p || p <= 0 || !t || t <= 0) {
      notify('error', 'Số tiền vay và kỳ hạn phải lớn hơn 0.');
      return;
    }
    setSubmitting(true);
    try {
      const created = await api.createLoan({
        customer_id: Number(customerId),
        disbursement_account_id: Number(accountId),
        principal: p,
        annual_rate_bps: r,
        term_months: t,
        method,
      });
      notify('success', `Đã tạo hồ sơ vay ${created.loan_code} (${formatVND(p)}).`);
      setCreateOpen(false);
      await loadAll();
      onDataChanged();
    } catch (err) {
      notify('error', err instanceof Error ? err.message : 'Không thể tạo khoản vay');
    } finally {
      setSubmitting(false);
    }
  };

  const handleRequestDisbursement = async (loan: Loan) => {
    setSubmitting(true);
    try {
      const res = await api.requestDisbursement(loan.id);
      notify(
        'warning',
        `Đã gửi yêu cầu giải ngân khoản vay ${loan.loan_code} (Mã duyệt #${res.approval_id}) — Chờ Checker phê duyệt.`
      );
      await loadAll();
      onDataChanged();
    } catch (err) {
      notify('error', err instanceof Error ? err.message : 'Không thể gửi duyệt giải ngân');
    } finally {
      setSubmitting(false);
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
    setSubmitting(true);
    try {
      await api.repayLoan(loan.id, loan.disbursement_account_id);
      notify('success', `Đã thu nợ kỳ tiếp theo cho khoản vay ${loan.loan_code}.`);
      await loadAll();
      if (schedLoan && schedLoan.id === loan.id) {
        const items = await api.getLoanSchedule(loan.id);
        setSchedule(items);
      }
      onDataChanged();
    } catch (err) {
      notify('error', err instanceof Error ? err.message : 'Không thể thu nợ khoản vay');
    } finally {
      setSubmitting(false);
    }
  };

  const customerAccounts = accounts.filter((a) => a.customer_id === customerId);
  const accountOptions = customerAccounts.length > 0 ? customerAccounts : accounts;

  const canRequestDisburse = user.role === 'ADMIN' || user.role === 'MAKER';

  const totalPrincipalDue = schedule.reduce((sum, s) => sum + s.principal_due, 0);
  const totalInterestDue = schedule.reduce((sum, s) => sum + s.interest_due, 0);
  const totalPenaltyDue = schedule.reduce((sum, s) => sum + s.penalty_due, 0);

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
      {nplSummary && (
        <div className="card">
          <div className="card-header" style={{ marginBottom: 10 }}>
            <div>
              <h3 className="card-title">NPL &amp; Dự phòng rủi ro tín dụng (Nhóm nợ 1–5)</h3>
              <div className="text-sm text-muted">
                Phân loại nợ tự động theo ngày quá hạn khi Chốt ngày (EOD): Nhóm 1 (0–9d: 0%), Nhóm 2 (10–90d: 5%), Nhóm 3–5 (NPL: 20%–100%).
              </div>
            </div>
            <span className={`badge ${nplSummary.npl_ratio_pct > 3 ? 'badge-danger' : 'badge-success'}`}>
              Tỷ lệ nợ xấu (NPL): {nplSummary.npl_ratio_pct.toFixed(2)}%
            </span>
          </div>

          <div className="kpi-grid" style={{ marginBottom: 12 }}>
            <div className="kpi-card">
              <div className="kpi-label">Tổng dư nợ gốc</div>
              <div className="kpi-value">{formatVND(nplSummary.total_outstanding)}</div>
            </div>
            <div className="kpi-card">
              <div className="kpi-label">Nợ xấu (Nhóm 3–5)</div>
              <div className="kpi-value" style={{ color: nplSummary.npl_outstanding > 0 ? '#b91c1c' : '#15803d' }}>
                {formatVND(nplSummary.npl_outstanding)}
              </div>
            </div>
            <div className="kpi-card">
              <div className="kpi-label">Quỹ dự phòng rủi ro đã trích</div>
              <div className="kpi-value" style={{ color: '#b45309' }}>
                {formatVND(nplSummary.total_provision)}
              </div>
            </div>
          </div>

          <div className="flex-row">
            {nplSummary.groups.map((g) => (
              <div
                key={g.debt_group}
                style={{
                  border: '1px solid var(--border)',
                  borderRadius: 8,
                  padding: '6px 12px',
                  background: 'var(--surface-subtle)',
                  fontSize: 12.5,
                }}
              >
                <strong>Nhóm {g.debt_group}</strong> ({g.label}):{' '}
                <span className="num">{g.loan_count} khoản</span> •{' '}
                <strong className="num">{formatVND(g.total_outstanding)}</strong>
              </div>
            ))}
          </div>
        </div>
      )}

      <div className="card">
      <div className="card-header">
        <h2 className="card-title flex-row">
          <Landmark size={18} color="#7c3aed" />
          Khoản vay &amp; Lịch trả nợ ({loans.length})
        </h2>
        <div className="flex-row">
          <button type="button" className="btn btn-secondary btn-sm" onClick={() => void loadAll()}>
            <RefreshCw size={14} /> Làm mới
          </button>
          <button
            type="button"
            className="btn btn-primary btn-sm"
            onClick={() => setCreateOpen(true)}
            disabled={customers.length === 0 || accounts.length === 0}
          >
            <Plus size={14} /> Tạo khoản vay mới
          </button>
        </div>
      </div>

      <div className="table-wrap">
        <table>
          <thead>
            <tr>
              <th>Mã khoản vay</th>
              <th>Khách hàng</th>
              <th>TK giải ngân</th>
              <th className="text-right">Số tiền vay</th>
              <th className="text-right">Dư nợ gốc</th>
              <th>Nhóm nợ / Dự phòng</th>
              <th>Lãi suất / Kỳ hạn</th>
              <th>Phương thức</th>
              <th>Trạng thái</th>
              <th className="text-right">Thao tác</th>
            </tr>
          </thead>
          <tbody>
            {loans.map((loan) => {
              const dg = loan.debt_group ?? 1;
              const dgBadge =
                dg >= 3 ? 'badge badge-danger' : dg === 2 ? 'badge badge-warning' : 'badge badge-success';
              return (
              <tr key={loan.id}>
                <td className="mono fw-700">{loan.loan_code}</td>
                <td className="fw-600">{loan.customer_name}</td>
                <td className="mono">{loan.disbursement_account_number}</td>
                <td className="text-right num fw-600">{formatVND(loan.principal)}</td>
                <td className="text-right num fw-700" style={{ color: '#7c3aed' }}>
                  {formatVND(loan.outstanding_principal)}
                </td>
                <td>
                  <span className={dgBadge}>Nhóm {dg}</span>
                  <div className="text-xs text-muted" style={{ marginTop: 3 }}>
                    QH: {loan.overdue_days ?? 0}d • DP: {formatVND(loan.provision_amount ?? 0)}
                  </div>
                </td>
                <td>
                  <div>{formatBps(loan.annual_rate_bps)}/năm</div>
                  <div className="text-xs text-muted">{loan.term_months} tháng</div>
                </td>
                <td>
                  <span className="badge badge-neutral">
                    {loan.method === 'FLAT' ? 'Lãi phẳng (FLAT)' : 'Dư nợ giảm dần'}
                  </span>
                </td>
                <td>
                  <span className={statusBadgeClass(loan.status)}>
                    {loanStatusLabel(loan.status)}
                  </span>
                </td>
                <td className="text-right">
                  <div className="flex-row" style={{ justifyContent: 'flex-end' }}>
                    {loan.status === 'PENDING' && canRequestDisburse && (
                      <button
                        type="button"
                        className="btn btn-accent btn-sm"
                        disabled={submitting}
                        onClick={() => void handleRequestDisbursement(loan)}
                      >
                        <Send size={13} /> Gửi duyệt giải ngân
                      </button>
                    )}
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
                        disabled={submitting}
                        onClick={() => void handleRepay(loan)}
                      >
                        <CreditCard size={14} /> Thu nợ kỳ
                      </button>
                    )}
                  </div>
                </td>
              </tr>
              );
            })}
            {!loading && loans.length === 0 && (
              <tr>
                <td colSpan={10} className="text-muted" style={{ textAlign: 'center', padding: 20 }}>
                  Chưa có khoản vay nào. Hãy nhấn &ldquo;Tạo khoản vay mới&rdquo; để khởi tạo hồ sơ vay.
                </td>
              </tr>
            )}
          </tbody>
        </table>
      </div>
      </div>

      {/* Create Loan Modal */}
      <Modal open={createOpen} title="Khởi tạo hồ sơ khoản vay mới" onClose={() => setCreateOpen(false)}>
        <form onSubmit={handleCreateLoan}>
          <div className="form-grid">
            <div className="field">
              <label htmlFor="ln-cust">Khách hàng vay</label>
              <select
                id="ln-cust"
                className="select"
                value={customerId}
                onChange={(e) => handleCustomerChange(Number(e.target.value))}
              >
                {customers.map((c) => (
                  <option key={c.id} value={c.id}>
                    {c.customer_code} — {c.full_name} ({c.kyc_status})
                  </option>
                ))}
              </select>
            </div>

            <div className="field">
              <label htmlFor="ln-acc">Tài khoản nhận giải ngân</label>
              <select
                id="ln-acc"
                className="select"
                value={accountId}
                onChange={(e) => setAccountId(Number(e.target.value))}
              >
                {accountOptions.map((a) => (
                  <option key={a.id} value={a.id}>
                    {a.account_number} — {a.customer_name}
                  </option>
                ))}
              </select>
            </div>

            <div className="field">
              <label htmlFor="ln-principal">Số tiền vay (VND)</label>
              <input
                id="ln-principal"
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
              <label htmlFor="ln-rate">Lãi suất năm (bps, 1200 = 12%)</label>
              <input
                id="ln-rate"
                className="input num"
                type="number"
                min={100}
                step={50}
                value={rateBps}
                onChange={(e) => setRateBps(e.target.value)}
                required
              />
            </div>

            <div className="field">
              <label htmlFor="ln-term">Kỳ hạn vay (tháng)</label>
              <input
                id="ln-term"
                className="input num"
                type="number"
                min={1}
                max={120}
                value={termMonths}
                onChange={(e) => setTermMonths(e.target.value)}
                required
              />
            </div>

            <div className="field">
              <label htmlFor="ln-method">Phương pháp tính lãi</label>
              <select
                id="ln-method"
                className="select"
                value={method}
                onChange={(e) => setMethod(e.target.value as LoanMethod)}
              >
                <option value="DECLINING">Dư nợ giảm dần (DECLINING)</option>
                <option value="FLAT">Lãi phẳng trên gốc ban đầu (FLAT)</option>
              </select>
            </div>
          </div>

          <div className="alert alert-info">
            Sau khi tạo hồ sơ (trạng thái <strong>PENDING</strong>), nhấn <strong>Gửi duyệt giải ngân</strong> để chuyển sang Checker phê duyệt và sinh lịch trả nợ chính thức.
          </div>

          <div className="flex-row" style={{ justifyContent: 'flex-end', marginTop: 14 }}>
            <button type="button" className="btn btn-secondary" onClick={() => setCreateOpen(false)}>
              Hủy
            </button>
            <button type="submit" className="btn btn-primary" disabled={submitting}>
              {submitting ? 'Đang tạo...' : 'Tạo hồ sơ vay'}
            </button>
          </div>
        </form>
      </Modal>

      {/* Schedule Modal */}
      <Modal
        open={Boolean(schedLoan)}
        title={`Lịch trả nợ khoản vay ${schedLoan?.loan_code ?? ''} — ${schedLoan?.customer_name ?? ''}`}
        onClose={() => setSchedLoan(null)}
        size="lg"
      >
        {schedLoan && (
          <div>
            <div className="alert alert-info flex-between">
              <div>
                Gốc vay: <strong className="num">{formatVND(schedLoan.principal)}</strong> • Dư nợ còn lại:{' '}
                <strong className="num">{formatVND(schedLoan.outstanding_principal)}</strong> • Phương thức:{' '}
                <strong>{schedLoan.method}</strong>
              </div>
              {schedLoan.status === 'ACTIVE' && (
                <button
                  type="button"
                  className="btn btn-primary btn-sm"
                  disabled={submitting}
                  onClick={() => void handleRepay(schedLoan)}
                >
                  <CreditCard size={14} /> Trả kỳ tiếp theo
                </button>
              )}
            </div>

            {loadingSched ? (
              <p className="text-muted">Đang tải lịch trả nợ...</p>
            ) : (
              <div className="table-wrap">
                <table>
                  <thead>
                    <tr>
                      <th>Kỳ</th>
                      <th>Ngày đến hạn</th>
                      <th className="text-right">Gốc phải trả</th>
                      <th className="text-right">Lãi phải trả</th>
                      <th className="text-right">Phí phạt</th>
                      <th className="text-right">Tổng kỳ</th>
                      <th className="text-right">Đã trả</th>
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
                        <td className="text-right num" style={{ color: item.penalty_due > 0 ? '#b91c1c' : undefined }}>
                          {formatVND(item.penalty_due)}
                        </td>
                        <td className="text-right num fw-600">
                          {formatVND(item.principal_due + item.interest_due + item.penalty_due)}
                        </td>
                        <td className="text-right num">{formatVND(item.paid_amount)}</td>
                        <td>
                          <span className={statusBadgeClass(item.status)}>{item.status}</span>
                        </td>
                      </tr>
                    ))}
                  </tbody>
                  {schedule.length > 0 && (
                    <tfoot>
                      <tr style={{ background: '#f8fafc', fontWeight: 700 }}>
                        <td colSpan={2}>Tổng cộng ({schedule.length} kỳ)</td>
                        <td className="text-right num">{formatVND(totalPrincipalDue)}</td>
                        <td className="text-right num">{formatVND(totalInterestDue)}</td>
                        <td className="text-right num">{formatVND(totalPenaltyDue)}</td>
                        <td className="text-right num">
                          {formatVND(totalPrincipalDue + totalInterestDue + totalPenaltyDue)}
                        </td>
                        <td colSpan={2} />
                      </tr>
                    </tfoot>
                  )}
                </table>
              </div>
            )}
          </div>
        )}
      </Modal>
    </div>
  );
};
