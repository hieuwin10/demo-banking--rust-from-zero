import React, { useCallback, useEffect, useState } from 'react';
import {
  AlertTriangle,
  CheckCircle2,
  Download,
  FileSpreadsheet,
  Printer,
  RefreshCw,
} from 'lucide-react';
import { api, downloadAccountEntriesCsv } from '../../api';
import type {
  Account,
  BalanceSheetReport,
  IncomeStatementReport,
  NplReport,
  ReportAccountLine,
} from '../../types';
import { formatDateTime, formatVND } from '../../utils/format';
import type { ToastKind } from '../Toast';

interface ReportsTabProps {
  notify: (kind: ToastKind, msg: string) => void;
}

function lineCode(l: ReportAccountLine): string {
  return l.code ?? l.gl_code ?? '';
}

function lineName(l: ReportAccountLine): string {
  return l.name ?? l.gl_name ?? '';
}

function lineAmount(l: ReportAccountLine): number {
  return l.balance ?? l.amount ?? 0;
}

export const ReportsTab: React.FC<ReportsTabProps> = ({ notify }) => {
  const [balanceSheet, setBalanceSheet] = useState<BalanceSheetReport | null>(null);
  const [incomeStmt, setIncomeStmt] = useState<IncomeStatementReport | null>(null);
  const [nplReport, setNplReport] = useState<NplReport | null>(null);
  const [accounts, setAccounts] = useState<Account[]>([]);
  const [selectedAccId, setSelectedAccId] = useState<number>(0);
  const [loading, setLoading] = useState(true);
  const [downloading, setDownloading] = useState(false);

  const loadAll = useCallback(async () => {
    setLoading(true);
    try {
      const [bs, is, npl, accs] = await Promise.all([
        api.getBalanceSheet(),
        api.getIncomeStatement(),
        api.getNplReport(),
        api.getAccounts(),
      ]);
      setBalanceSheet(bs);
      setIncomeStmt(is);
      setNplReport(npl);
      setAccounts(accs);
      if (accs.length > 0) {
        setSelectedAccId((prev) => (accs.some((a) => a.id === prev) ? prev : accs[0].id));
      }
    } catch (err) {
      notify('error', err instanceof Error ? err.message : 'Lỗi tải báo cáo tài chính');
    } finally {
      setLoading(false);
    }
  }, [notify]);

  useEffect(() => {
    void loadAll();
  }, [loadAll]);

  const handleDownloadCsv = async () => {
    const acc = accounts.find((a) => a.id === selectedAccId);
    if (!acc) return;
    setDownloading(true);
    try {
      await downloadAccountEntriesCsv(acc.id, acc.account_number);
      notify('success', `Đã tải sao kê CSV cho tài khoản ${acc.account_number}.`);
    } catch (err) {
      notify('error', err instanceof Error ? err.message : 'Không thể tải sao kê CSV');
    } finally {
      setDownloading(false);
    }
  };

  return (
    <div className="print-report-area" style={{ display: 'flex', flexDirection: 'column', gap: 18 }}>
      <div className="flex-between">
        <div>
          <h2 style={{ margin: 0, fontSize: 20 }} className="flex-row">
            <FileSpreadsheet size={20} color="#0f766e" />
            Báo cáo Tài chính &amp; Xuất dữ liệu (Balance Sheet / P&amp;L / NPL / CSV)
          </h2>
          <div className="text-sm text-muted">
            Số liệu tổng hợp trực tiếp từ Sổ cái kép (General Ledger) theo ngày nghiệp vụ{' '}
            <strong>{balanceSheet ? formatDateTime(balanceSheet.business_date) : '...'}</strong>.
          </div>
        </div>
        <div className="flex-row no-print">
          <button
            type="button"
            className="btn btn-secondary btn-sm"
            onClick={() => void loadAll()}
            disabled={loading}
          >
            <RefreshCw size={14} /> Làm mới
          </button>
          <button
            type="button"
            className="btn btn-primary btn-sm"
            onClick={() => window.print()}
          >
            <Printer size={14} /> In báo cáo / Lưu PDF
          </button>
        </div>
      </div>

      {/* CSV Export Card */}
      <div className="card no-print">
        <div className="card-header" style={{ marginBottom: 10 }}>
          <h3 className="card-title flex-row">
            <Download size={17} color="#1d4ed8" />
            Xuất Sao kê tài khoản chuẩn UTF-8 CSV
          </h3>
        </div>
        <div className="flex-row">
          <select
            className="select"
            style={{ maxWidth: 380 }}
            value={selectedAccId}
            onChange={(e) => setSelectedAccId(Number(e.target.value))}
            aria-label="Chọn tài khoản xuất sao kê CSV"
          >
            {accounts.map((a) => (
              <option key={a.id} value={a.id}>
                {a.account_number} [{a.currency ?? 'VND'}] — {a.customer_name}
              </option>
            ))}
          </select>
          <button
            type="button"
            className="btn btn-accent"
            disabled={downloading || !selectedAccId}
            onClick={() => void handleDownloadCsv()}
          >
            <Download size={15} /> {downloading ? 'Đang tải...' : 'Tải sao kê CSV'}
          </button>
        </div>
      </div>

      {/* Balance Sheet */}
      {balanceSheet && (
        <div className="card">
          <div className="card-header">
            <h3 className="card-title">Bảng Cân đối Kế toán (Balance Sheet)</h3>
            <span className={`badge ${balanceSheet.is_balanced ? 'badge-success' : 'badge-danger'}`}>
              {balanceSheet.is_balanced
                ? 'CÂN ĐỐI TÀI SẢN = NGUỒN VỐN'
                : 'CẢNH BÁO LỆCH CÂN ĐỐI'}
            </span>
          </div>

          <div
            className={`alert ${balanceSheet.is_balanced ? 'alert-success' : 'alert-danger'}`}
          >
            {balanceSheet.is_balanced ? <CheckCircle2 size={18} /> : <AlertTriangle size={18} />}
            <div>
              <strong>
                {balanceSheet.is_balanced
                  ? 'CÂN ĐỐI TÀI SẢN = NGUỒN VỐN'
                  : 'MẤT CÂN ĐỐI KẾ TOÁN'}
              </strong>
              <div className="text-sm">
                Tổng Tài sản: <strong className="num">{formatVND(balanceSheet.total_assets)}</strong> • Tổng Nợ + Vốn CSH + Lợi nhuận:{' '}
                <strong className="num">{formatVND(balanceSheet.total_liabilities_and_equity)}</strong>
              </div>
            </div>
          </div>

          <div
            style={{
              display: 'grid',
              gridTemplateColumns: 'repeat(auto-fit, minmax(320px, 1fr))',
              gap: 16,
            }}
          >
            <div className="table-wrap">
              <table>
                <thead>
                  <tr>
                    <th colSpan={3}>TÀI SẢN (ASSETS)</th>
                  </tr>
                  <tr>
                    <th>Mã</th>
                    <th>Khoản mục</th>
                    <th className="text-right">Số dư</th>
                  </tr>
                </thead>
                <tbody>
                  {balanceSheet.assets.map((item, idx) => (
                    <tr key={`${lineCode(item)}-${idx}`}>
                      <td className="mono fw-600">{lineCode(item)}</td>
                      <td>{lineName(item)}</td>
                      <td className="text-right num fw-600">{formatVND(lineAmount(item))}</td>
                    </tr>
                  ))}
                </tbody>
                <tfoot>
                  <tr style={{ background: '#f8fafc', fontWeight: 700 }}>
                    <td colSpan={2}>TỔNG TÀI SẢN</td>
                    <td className="text-right num" style={{ color: '#0f766e' }}>
                      {formatVND(balanceSheet.total_assets)}
                    </td>
                  </tr>
                </tfoot>
              </table>
            </div>

            <div className="table-wrap">
              <table>
                <thead>
                  <tr>
                    <th colSpan={3}>NGUỒN VỐN (NỢ PHẢI TRẢ + VỐN CSH)</th>
                  </tr>
                  <tr>
                    <th>Mã</th>
                    <th>Khoản mục</th>
                    <th className="text-right">Số dư</th>
                  </tr>
                </thead>
                <tbody>
                  {balanceSheet.liabilities.map((item, idx) => (
                    <tr key={`L-${lineCode(item)}-${idx}`}>
                      <td className="mono fw-600">{lineCode(item)}</td>
                      <td>{lineName(item)} (Nợ phải trả)</td>
                      <td className="text-right num fw-600">{formatVND(lineAmount(item))}</td>
                    </tr>
                  ))}
                  {balanceSheet.equity.map((item, idx) => (
                    <tr key={`E-${lineCode(item)}-${idx}`}>
                      <td className="mono fw-600">{lineCode(item)}</td>
                      <td>{lineName(item)} (Vốn CSH)</td>
                      <td className="text-right num fw-600">{formatVND(lineAmount(item))}</td>
                    </tr>
                  ))}
                  <tr>
                    <td className="mono fw-600">P&amp;L</td>
                    <td>Lợi nhuận ròng lũy kế</td>
                    <td className="text-right num fw-600">{formatVND(balanceSheet.net_income)}</td>
                  </tr>
                </tbody>
                <tfoot>
                  <tr style={{ background: '#f8fafc', fontWeight: 700 }}>
                    <td colSpan={2}>TỔNG NGUỒN VỐN</td>
                    <td className="text-right num" style={{ color: '#0f766e' }}>
                      {formatVND(balanceSheet.total_liabilities_and_equity)}
                    </td>
                  </tr>
                </tfoot>
              </table>
            </div>
          </div>
        </div>
      )}

      {/* Income Statement & NPL Grid */}
      <div
        style={{
          display: 'grid',
          gridTemplateColumns: 'repeat(auto-fit, minmax(340px, 1fr))',
          gap: 16,
        }}
      >
        {incomeStmt && (
          <div className="card">
            <div className="card-header">
              <h3 className="card-title">Báo cáo Kết quả Kinh doanh (P&amp;L)</h3>
              <span className={`badge ${incomeStmt.net_profit >= 0 ? 'badge-success' : 'badge-warning'}`}>
                Lợi nhuận ròng: {formatVND(incomeStmt.net_profit)}
              </span>
            </div>

            <div className="table-wrap">
              <table>
                <thead>
                  <tr>
                    <th>Mã</th>
                    <th>Khoản mục Thu nhập / Chi phí</th>
                    <th className="text-right">Số tiền</th>
                  </tr>
                </thead>
                <tbody>
                  {incomeStmt.incomes.map((item, idx) => (
                    <tr key={`I-${idx}`}>
                      <td className="mono fw-600">{lineCode(item)}</td>
                      <td>{lineName(item)} (Thu nhập)</td>
                      <td className="text-right num" style={{ color: '#15803d' }}>
                        +{formatVND(lineAmount(item))}
                      </td>
                    </tr>
                  ))}
                  {incomeStmt.expenses.map((item, idx) => (
                    <tr key={`X-${idx}`}>
                      <td className="mono fw-600">{lineCode(item)}</td>
                      <td>{lineName(item)} (Chi phí)</td>
                      <td className="text-right num" style={{ color: '#b91c1c' }}>
                        -{formatVND(lineAmount(item))}
                      </td>
                    </tr>
                  ))}
                </tbody>
                <tfoot>
                  <tr style={{ background: '#f8fafc', fontWeight: 700 }}>
                    <td colSpan={2}>
                      LỢI NHUẬN RÒNG (Thu {formatVND(incomeStmt.total_income)} − Chi{' '}
                      {formatVND(incomeStmt.total_expense)})
                    </td>
                    <td className="text-right num" style={{ color: '#0f766e' }}>
                      {formatVND(incomeStmt.net_profit)}
                    </td>
                  </tr>
                </tfoot>
              </table>
            </div>
          </div>
        )}

        {nplReport && (
          <div className="card">
            <div className="card-header">
              <h3 className="card-title">Báo cáo Nợ xấu &amp; Dự phòng (NPL)</h3>
              <span className="badge badge-info">
                NPL: {nplReport.npl_ratio_pct.toFixed(2)}%
              </span>
            </div>

            <div className="table-wrap">
              <table>
                <thead>
                  <tr>
                    <th>Nhóm nợ</th>
                    <th className="text-right">Số khoản</th>
                    <th className="text-right">Dư nợ</th>
                    <th className="text-right">Dự phòng</th>
                  </tr>
                </thead>
                <tbody>
                  {nplReport.groups.map((g) => (
                    <tr key={g.debt_group}>
                      <td className="fw-600">
                        Nhóm {g.debt_group} — {g.label}
                      </td>
                      <td className="text-right num">{g.loan_count}</td>
                      <td className="text-right num">{formatVND(g.total_outstanding)}</td>
                      <td className="text-right num">{formatVND(g.total_provision)}</td>
                    </tr>
                  ))}
                </tbody>
                <tfoot>
                  <tr style={{ background: '#f8fafc', fontWeight: 700 }}>
                    <td>Tổng cộng</td>
                    <td />
                    <td className="text-right num">{formatVND(nplReport.total_outstanding)}</td>
                    <td className="text-right num">{formatVND(nplReport.total_provision)}</td>
                  </tr>
                </tfoot>
              </table>
            </div>
          </div>
        )}
      </div>
    </div>
  );
};
