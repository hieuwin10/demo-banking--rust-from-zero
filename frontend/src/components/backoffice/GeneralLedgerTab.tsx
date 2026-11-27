import React, { useEffect, useState } from 'react';
import { AlertTriangle, BookOpenCheck, CheckCircle2, FileSpreadsheet, RefreshCw } from 'lucide-react';
import { api } from '../../api';
import type { GlJournal, TrialBalanceResponse } from '../../types';
import { formatDateTime, formatVND, glTypeLabel } from '../../utils/format';
import type { ToastKind } from '../Toast';

interface GeneralLedgerTabProps {
  notify: (kind: ToastKind, msg: string) => void;
}

export const GeneralLedgerTab: React.FC<GeneralLedgerTabProps> = ({ notify }) => {
  const [subTab, setSubTab] = useState<'trial' | 'journals'>('trial');
  const [trial, setTrial] = useState<TrialBalanceResponse | null>(null);
  const [journals, setJournals] = useState<GlJournal[]>([]);
  const [loading, setLoading] = useState(true);

  const loadAll = async () => {
    setLoading(true);
    try {
      const [tb, jn] = await Promise.all([api.getTrialBalance(), api.getJournals()]);
      setTrial(tb);
      setJournals(jn);
    } catch (err) {
      notify('error', err instanceof Error ? err.message : 'Lỗi tải Sổ cái kép (GL)');
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    void loadAll();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
      <div className="card">
        <div className="card-header">
          <div>
            <h2 className="card-title flex-row">
              <BookOpenCheck size={18} color="#0f766e" />
              Sổ cái kép (General Ledger)
            </h2>
            <div className="text-sm text-muted">
              Hệ thống kế toán kép chuẩn Fineract: Tổng phát sinh Nợ (Debit) luôn bằng Tổng phát sinh Có (Credit).
            </div>
          </div>

          <div className="flex-row">
            <button
              type="button"
              className={`btn btn-sm ${subTab === 'trial' ? 'btn-primary' : 'btn-secondary'}`}
              onClick={() => setSubTab('trial')}
            >
              <FileSpreadsheet size={14} /> Bảng cân đối thử
            </button>
            <button
              type="button"
              className={`btn btn-sm ${subTab === 'journals' ? 'btn-primary' : 'btn-secondary'}`}
              onClick={() => setSubTab('journals')}
            >
              <BookOpenCheck size={14} /> Nhật ký bút toán ({journals.length})
            </button>
            <button
              type="button"
              className="btn btn-secondary btn-sm"
              onClick={() => void loadAll()}
            >
              <RefreshCw size={14} /> Làm mới
            </button>
          </div>
        </div>

        {/* Trial Balance Verification Banner */}
        {trial && (
          <div
            className={`alert ${trial.is_balanced ? 'alert-success' : 'alert-danger'}`}
            style={{ justifyContent: 'space-between', alignItems: 'center' }}
          >
            <div className="flex-row">
              {trial.is_balanced ? <CheckCircle2 size={20} /> : <AlertTriangle size={20} />}
              <div>
                <strong>
                  {trial.is_balanced
                    ? 'CÂN ĐỐI — Tổng Nợ == Tổng Có'
                    : 'CẢNH BÁO MẤT CÂN ĐỐI — Tổng Nợ != Tổng Có'}
                </strong>
                <div className="text-sm">
                  Tổng Nợ: <strong className="num">{formatVND(trial.grand_total_debit)}</strong> • Tổng Có:{' '}
                  <strong className="num">{formatVND(trial.grand_total_credit)}</strong>
                </div>
              </div>
            </div>
            <span className={`badge ${trial.is_balanced ? 'badge-success' : 'badge-danger'}`}>
              {trial.is_balanced ? 'CÂN ĐỐI' : 'LỆCH SỐ'}
            </span>
          </div>
        )}

        {subTab === 'trial' && (
          <div className="table-wrap">
            <table>
              <thead>
                <tr>
                  <th>Mã TK</th>
                  <th>Tên tài khoản Sổ cái</th>
                  <th>Phân loại</th>
                  <th className="text-right">Phát sinh Nợ (Debit)</th>
                  <th className="text-right">Phát sinh Có (Credit)</th>
                  <th className="text-right">Số dư ròng</th>
                </tr>
              </thead>
              <tbody>
                {trial?.accounts.map((row) => (
                  <tr key={row.code}>
                    <td className="mono fw-700">{row.code}</td>
                    <td className="fw-600">{row.name}</td>
                    <td>
                      <span className="badge badge-neutral">{glTypeLabel(row.account_type)}</span>
                    </td>
                    <td className="text-right num">{formatVND(row.total_debit)}</td>
                    <td className="text-right num">{formatVND(row.total_credit)}</td>
                    <td className="text-right num fw-700">{formatVND(row.balance)}</td>
                  </tr>
                ))}
                {!loading && (!trial || trial.accounts.length === 0) && (
                  <tr>
                    <td colSpan={6} className="text-muted" style={{ textAlign: 'center', padding: 20 }}>
                      Chưa có dữ liệu bảng cân đối thử.
                    </td>
                  </tr>
                )}
              </tbody>
              {trial && (
                <tfoot>
                  <tr style={{ background: '#f8fafc', fontWeight: 700 }}>
                    <td colSpan={3}>TỔNG CỘNG BẢNG CÂN ĐỐI THỬ</td>
                    <td className="text-right num" style={{ color: '#0f766e' }}>
                      {formatVND(trial.grand_total_debit)}
                    </td>
                    <td className="text-right num" style={{ color: '#0f766e' }}>
                      {formatVND(trial.grand_total_credit)}
                    </td>
                    <td className="text-right">
                      {trial.is_balanced ? (
                        <span className="badge badge-success">NỢ = CÓ</span>
                      ) : (
                        <span className="badge badge-danger">CHÊNH LỆCH</span>
                      )}
                    </td>
                  </tr>
                </tfoot>
              )}
            </table>
          </div>
        )}

        {subTab === 'journals' && (
          <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
            {journals.map((j) => (
              <div
                key={j.id}
                style={{
                  border: '1px solid var(--border)',
                  borderRadius: 10,
                  overflow: 'hidden',
                  background: '#ffffff',
                }}
              >
                <div
                  className="flex-between"
                  style={{
                    padding: '10px 14px',
                    background: '#f8fafc',
                    borderBottom: '1px solid var(--border)',
                  }}
                >
                  <div className="flex-row">
                    <span className="mono fw-700">#{j.id}</span>
                    <span className="badge badge-info mono">{j.reference}</span>
                    <span className="fw-600">{j.description}</span>
                  </div>
                  <div className="text-xs text-muted">
                    Ngày NV: <strong>{formatDateTime(j.business_date)}</strong> • Ghi sổ:{' '}
                    {formatDateTime(j.created_at)}
                  </div>
                </div>
                <table style={{ fontSize: 13 }}>
                  <thead>
                    <tr>
                      <th style={{ width: 110 }}>Mã TK</th>
                      <th>Tài khoản Sổ cái</th>
                      <th className="text-right" style={{ width: 180 }}>Nợ (Debit)</th>
                      <th className="text-right" style={{ width: 180 }}>Có (Credit)</th>
                    </tr>
                  </thead>
                  <tbody>
                    {j.lines.map((line, idx) => (
                      <tr key={`${j.id}-${idx}`}>
                        <td className="mono fw-600">{line.gl_code}</td>
                        <td>{line.gl_name}</td>
                        <td className="text-right num">
                          {line.debit > 0 ? formatVND(line.debit) : '—'}
                        </td>
                        <td className="text-right num">
                          {line.credit > 0 ? formatVND(line.credit) : '—'}
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            ))}
            {!loading && journals.length === 0 && (
              <p className="text-muted" style={{ textAlign: 'center', padding: 20 }}>
                Chưa có bút toán nào trong sổ nhật ký.
              </p>
            )}
          </div>
        )}
      </div>
    </div>
  );
};
