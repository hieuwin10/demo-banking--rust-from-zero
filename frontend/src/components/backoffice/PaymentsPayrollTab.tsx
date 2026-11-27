import React, { useCallback, useEffect, useState } from 'react';
import {
  Briefcase,
  CalendarSync,
  FileSpreadsheet,
  Plus,
  Receipt,
  RefreshCw,
  Trash2,
} from 'lucide-react';
import { api } from '../../api';
import type {
  Account,
  BillPayment,
  PayrollBatch,
  StandingOrder,
  User,
} from '../../types';
import { formatDateTime, formatNumber, formatVND, statusBadgeClass } from '../../utils/format';
import type { ToastKind } from '../Toast';

interface PaymentsPayrollTabProps {
  user: User;
  notify: (kind: ToastKind, msg: string) => void;
  onDataChanged: () => void;
}

const SAMPLE_PAYROLL_CSV = `100002,1500000,Luong T11\n100002,500000,Thuong hieu suat`;

export const PaymentsPayrollTab: React.FC<PaymentsPayrollTabProps> = ({
  user,
  notify,
  onDataChanged,
}) => {
  const [accounts, setAccounts] = useState<Account[]>([]);
  const [standingOrders, setStandingOrders] = useState<StandingOrder[]>([]);
  const [bills, setBills] = useState<BillPayment[]>([]);
  const [batches, setBatches] = useState<PayrollBatch[]>([]);
  const [loading, setLoading] = useState(true);

  // Standing order form
  const [soFromId, setSoFromId] = useState<number>(0);
  const [soToAcc, setSoToAcc] = useState('100002');
  const [soAmount, setSoAmount] = useState('500000');
  const [soFreq, setSoFreq] = useState('30');
  const [soDesc, setSoDesc] = useState('Chuyển khoản định kỳ hàng tháng');
  const [soSubmitting, setSoSubmitting] = useState(false);

  // Bill payment form
  const [billAccId, setBillAccId] = useState<number>(0);
  const [billProvider, setBillProvider] = useState('Điện EVN');
  const [billCode, setBillCode] = useState('EVN-HN-9901');
  const [billAmount, setBillAmount] = useState('500000');
  const [billSubmitting, setBillSubmitting] = useState(false);

  // Corporate CSV payroll form
  const [payAccId, setPayAccId] = useState<number>(0);
  const [payBatchName, setPayBatchName] = useState('Chi lương tháng 11/2026');
  const [payCsv, setPayCsv] = useState('100002,1500000,Luong T11');
  const [paySubmitting, setPaySubmitting] = useState(false);

  const loadAll = useCallback(async () => {
    setLoading(true);
    try {
      const [aList, soList, bList, pList] = await Promise.all([
        api.getAccounts(),
        api.getStandingOrders(),
        api.getBills(),
        api.getPayrollBatches(),
      ]);
      setAccounts(aList);
      setStandingOrders(soList);
      setBills(bList);
      setBatches(pList);

      if (aList.length > 0) {
        setSoFromId((prev) => (aList.some((a) => a.id === prev) ? prev : aList[0].id));
        setBillAccId((prev) => (aList.some((a) => a.id === prev) ? prev : aList[0].id));
        setPayAccId((prev) => (aList.some((a) => a.id === prev) ? prev : aList[0].id));
      }
    } catch (err) {
      notify('error', err instanceof Error ? err.message : 'Lỗi tải dữ liệu thanh toán & chi lương');
    } finally {
      setLoading(false);
    }
  }, [notify]);

  useEffect(() => {
    void loadAll();
  }, [loadAll]);

  const handleCreateStandingOrder = async (e: React.FormEvent) => {
    e.preventDefault();
    setSoSubmitting(true);
    try {
      await api.createStandingOrder({
        from_account_id: Number(soFromId),
        to_account_number: soToAcc.trim(),
        amount: Number(soAmount),
        frequency_days: Number(soFreq),
        description: soDesc.trim(),
      });
      notify('success', 'Đã tạo lệnh chi định kỳ (Standing Order).');
      await loadAll();
    } catch (err) {
      notify('error', err instanceof Error ? err.message : 'Không thể tạo lệnh chi định kỳ');
    } finally {
      setSoSubmitting(false);
    }
  };

  const handleDeleteStandingOrder = async (id: number) => {
    try {
      await api.deleteStandingOrder(id);
      notify('info', `Đã hủy lệnh chi định kỳ #${id}.`);
      await loadAll();
    } catch (err) {
      notify('error', err instanceof Error ? err.message : 'Không thể hủy lệnh chi định kỳ');
    }
  };

  const handlePayBill = async (e: React.FormEvent) => {
    e.preventDefault();
    setBillSubmitting(true);
    try {
      const paid = await api.payBill({
        account_id: Number(billAccId),
        provider: billProvider,
        bill_code: billCode.trim(),
        amount: Number(billAmount),
      });
      notify('success', `Thanh toán hóa đơn ${paid.provider} (${formatVND(paid.amount)}) thành công.`);
      await loadAll();
      onDataChanged();
    } catch (err) {
      notify('error', err instanceof Error ? err.message : 'Thanh toán hóa đơn thất bại');
    } finally {
      setBillSubmitting(false);
    }
  };

  const handleRunPayroll = async (e: React.FormEvent) => {
    e.preventDefault();
    setPaySubmitting(true);
    try {
      const batch = await api.runCorporatePayroll({
        source_account_id: Number(payAccId),
        batch_name: payBatchName.trim() || 'Chi lương CSV',
        csv_content: payCsv,
      });
      notify(
        'success',
        `Chi lương thành công lô "${batch.batch_name}": ${batch.total_count} giao dịch, tổng ${formatVND(batch.total_amount)}.`
      );
      await loadAll();
      onDataChanged();
    } catch (err) {
      notify('error', err instanceof Error ? err.message : 'Chi lương theo lô CSV thất bại');
    } finally {
      setPaySubmitting(false);
    }
  };

  const canRunPayroll = user.role === 'ADMIN' || user.role === 'MAKER';

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 18 }}>
      <div className="flex-between">
        <div>
          <h2 style={{ margin: 0, fontSize: 20 }} className="flex-row">
            <Receipt size={20} color="#0f766e" />
            Thanh toán Hóa đơn, Lệnh chi Định kỳ &amp; Chi lương Doanh nghiệp
          </h2>
          <div className="text-sm text-muted">
            Thanh toán hóa đơn dịch vụ, thiết lập lệnh chuyển tiền tự động khi EOD và chi trả lương hàng loạt theo tệp CSV.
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

      {/* Bill Pay + Standing Orders Grid */}
      <div
        style={{
          display: 'grid',
          gridTemplateColumns: 'repeat(auto-fit, minmax(360px, 1fr))',
          gap: 16,
        }}
      >
        {/* Bill Payment */}
        <div className="card">
          <div className="card-header">
            <h3 className="card-title flex-row">
              <Receipt size={17} color="#0f766e" />
              Thanh toán hóa đơn (Bill Pay)
            </h3>
          </div>
          <form onSubmit={handlePayBill}>
            <div className="field">
              <label htmlFor="bp-acc">Tài khoản thanh toán</label>
              <select
                id="bp-acc"
                className="select"
                value={billAccId}
                onChange={(e) => setBillAccId(Number(e.target.value))}
              >
                {accounts.map((a) => (
                  <option key={a.id} value={a.id}>
                    {a.account_number} — {a.customer_name} ({formatVND(a.balance)})
                  </option>
                ))}
              </select>
            </div>
            <div className="form-grid">
              <div className="field">
                <label htmlFor="bp-prov">Nhà cung cấp dịch vụ</label>
                <select
                  id="bp-prov"
                  className="select"
                  value={billProvider}
                  onChange={(e) => setBillProvider(e.target.value)}
                >
                  <option value="Điện EVN">Điện EVN</option>
                  <option value="Nước sạch">Nước sạch</option>
                  <option value="Internet FPT">Internet FPT</option>
                  <option value="Internet VNPT">Internet VNPT</option>
                </select>
              </div>
              <div className="field">
                <label htmlFor="bp-code">Mã hóa đơn / Khách hàng</label>
                <input
                  id="bp-code"
                  className="input mono"
                  value={billCode}
                  onChange={(e) => setBillCode(e.target.value)}
                  required
                />
              </div>
            </div>
            <div className="field">
              <label htmlFor="bp-amt">Số tiền thanh toán (VND)</label>
              <input
                id="bp-amt"
                className="input num"
                type="number"
                min={1000}
                step={1000}
                value={billAmount}
                onChange={(e) => setBillAmount(e.target.value)}
                required
              />
            </div>
            <button type="submit" className="btn btn-primary" disabled={billSubmitting}>
              <Receipt size={14} /> {billSubmitting ? 'Đang thanh toán...' : 'Thanh toán hóa đơn'}
            </button>
          </form>

          <div className="divider" />
          <h4 style={{ margin: '0 0 8px', fontSize: 13.5 }}>Lịch sử thanh toán hóa đơn ({bills.length})</h4>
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
                    <td colSpan={4} className="text-muted text-sm" style={{ textAlign: 'center', padding: 14 }}>
                      Chưa có hóa đơn nào được thanh toán.
                    </td>
                  </tr>
                )}
              </tbody>
            </table>
          </div>
        </div>

        {/* Standing Orders */}
        <div className="card">
          <div className="card-header">
            <h3 className="card-title flex-row">
              <CalendarSync size={17} color="#1d4ed8" />
              Lệnh chi định kỳ (Standing Orders)
            </h3>
          </div>
          <form onSubmit={handleCreateStandingOrder}>
            <div className="form-grid">
              <div className="field">
                <label htmlFor="so-from">Tài khoản nguồn</label>
                <select
                  id="so-from"
                  className="select"
                  value={soFromId}
                  onChange={(e) => setSoFromId(Number(e.target.value))}
                >
                  {accounts.map((a) => (
                    <option key={a.id} value={a.id}>
                      {a.account_number} — {a.customer_name}
                    </option>
                  ))}
                </select>
              </div>
              <div className="field">
                <label htmlFor="so-to">Số TK nhận</label>
                <input
                  id="so-to"
                  className="input mono"
                  value={soToAcc}
                  onChange={(e) => setSoToAcc(e.target.value)}
                  required
                />
              </div>
              <div className="field">
                <label htmlFor="so-amt">Số tiền mỗi kỳ (VND)</label>
                <input
                  id="so-amt"
                  className="input num"
                  type="number"
                  min={1000}
                  step={1000}
                  value={soAmount}
                  onChange={(e) => setSoAmount(e.target.value)}
                  required
                />
              </div>
              <div className="field">
                <label htmlFor="so-freq">Chu kỳ (ngày)</label>
                <input
                  id="so-freq"
                  className="input num"
                  type="number"
                  min={1}
                  value={soFreq}
                  onChange={(e) => setSoFreq(e.target.value)}
                  required
                />
              </div>
            </div>
            <div className="field">
              <label htmlFor="so-desc">Nội dung định kỳ</label>
              <input
                id="so-desc"
                className="input"
                value={soDesc}
                onChange={(e) => setSoDesc(e.target.value)}
              />
            </div>
            <button type="submit" className="btn btn-accent" disabled={soSubmitting}>
              <Plus size={14} /> {soSubmitting ? 'Đang tạo...' : 'Tạo lệnh định kỳ'}
            </button>
          </form>

          <div className="divider" />
          <h4 style={{ margin: '0 0 8px', fontSize: 13.5 }}>Danh sách lệnh định kỳ ({standingOrders.length})</h4>
          <div className="table-wrap">
            <table>
              <thead>
                <tr>
                  <th>Đích</th>
                  <th className="text-right">Số tiền</th>
                  <th>Chu kỳ / Chạy tiếp</th>
                  <th>Trạng thái</th>
                  <th className="text-right">Hủy</th>
                </tr>
              </thead>
              <tbody>
                {standingOrders.map((so) => (
                  <tr key={so.id}>
                    <td>
                      <div className="mono fw-600">→ {so.to_account_number}</div>
                      <div className="text-xs text-muted">{so.description}</div>
                    </td>
                    <td className="text-right num fw-700">{formatVND(so.amount)}</td>
                    <td className="text-xs">
                      <div>Mỗi {so.frequency_days} ngày</div>
                      <div className="text-muted">Kỳ tới: {formatDateTime(so.next_run_date)}</div>
                    </td>
                    <td>
                      <span className={statusBadgeClass(so.status)}>{so.status}</span>
                    </td>
                    <td className="text-right">
                      {so.status === 'ACTIVE' && (
                        <button
                          type="button"
                          className="btn btn-danger btn-sm"
                          onClick={() => void handleDeleteStandingOrder(so.id)}
                        >
                          <Trash2 size={13} /> Hủy
                        </button>
                      )}
                    </td>
                  </tr>
                ))}
                {standingOrders.length === 0 && (
                  <tr>
                    <td colSpan={5} className="text-muted text-sm" style={{ textAlign: 'center', padding: 14 }}>
                      Chưa có lệnh chi định kỳ nào.
                    </td>
                  </tr>
                )}
              </tbody>
            </table>
          </div>
        </div>
      </div>

      {/* Corporate CSV Payroll */}
      <div className="card">
        <div className="card-header">
          <div>
            <h3 className="card-title flex-row">
              <Briefcase size={18} color="#7c3aed" />
              Chi lương hàng loạt CSV (Khách hàng Doanh nghiệp)
            </h3>
            <div className="text-sm text-muted">
              Định dạng mỗi dòng: <code className="mono">so_tai_khoan,so_tien,ghi_chu</code> — Toàn bộ lô chạy nguyên tử ACID trong 1 giao dịch SQLite.
            </div>
          </div>

          <button
            type="button"
            className="btn btn-secondary btn-sm"
            onClick={() => setPayCsv(SAMPLE_PAYROLL_CSV)}
          >
            <FileSpreadsheet size={14} /> Nạp mẫu CSV
          </button>
        </div>

        <form onSubmit={handleRunPayroll}>
          <div className="form-grid">
            <div className="field">
              <label htmlFor="pay-acc">Tài khoản doanh nghiệp chi trả</label>
              <select
                id="pay-acc"
                className="select"
                value={payAccId}
                onChange={(e) => setPayAccId(Number(e.target.value))}
              >
                {accounts.map((a) => (
                  <option key={a.id} value={a.id}>
                    {a.account_number} — {a.customer_name} ({formatVND(a.balance)})
                  </option>
                ))}
              </select>
            </div>
            <div className="field">
              <label htmlFor="pay-batch">Tên lô chi lương</label>
              <input
                id="pay-batch"
                className="input"
                value={payBatchName}
                onChange={(e) => setPayBatchName(e.target.value)}
                required
              />
            </div>
          </div>

          <div className="field">
            <label htmlFor="pay-csv">Danh sách chi lương CSV</label>
            <textarea
              id="pay-csv"
              className="textarea mono text-sm"
              rows={4}
              value={payCsv}
              onChange={(e) => setPayCsv(e.target.value)}
              placeholder="100002,1500000,Luong T11"
              required
            />
          </div>

          <button
            type="submit"
            className="btn btn-primary"
            disabled={paySubmitting || !canRunPayroll}
          >
            <Briefcase size={15} /> {paySubmitting ? 'Đang chi lương...' : 'Thực hiện chi lương lô CSV'}
          </button>
        </form>

        <div className="divider" />
        <h4 style={{ margin: '0 0 10px', fontSize: 14 }}>Lịch sử các lô chi lương ({batches.length})</h4>
        <div className="table-wrap">
          <table>
            <thead>
              <tr>
                <th>ID</th>
                <th>Tên lô chi lương</th>
                <th className="text-right">Số nhân sự</th>
                <th className="text-right">Tổng tiền chi</th>
                <th>Thời gian</th>
              </tr>
            </thead>
            <tbody>
              {batches.map((b) => (
                <tr key={b.id}>
                  <td className="mono fw-700">#{b.id}</td>
                  <td className="fw-600">{b.batch_name}</td>
                  <td className="text-right num">{formatNumber(b.total_count)}</td>
                  <td className="text-right num fw-700" style={{ color: '#0f766e' }}>
                    {formatVND(b.total_amount)}
                  </td>
                  <td className="text-sm text-muted">{formatDateTime(b.created_at)}</td>
                </tr>
              ))}
              {batches.length === 0 && (
                <tr>
                  <td colSpan={5} className="text-muted" style={{ textAlign: 'center', padding: 18 }}>
                    Chưa có lô chi lương nào được thực hiện.
                  </td>
                </tr>
              )}
            </tbody>
          </table>
        </div>
      </div>
    </div>
  );
};
