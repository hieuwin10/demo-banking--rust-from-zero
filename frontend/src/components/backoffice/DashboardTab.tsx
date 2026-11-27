import React, { useEffect, useState } from 'react';
import {
  AlertTriangle,
  CheckCircle2,
  ClipboardCheck,
  Landmark,
  PiggyBank,
  RefreshCw,
  Save,
  Settings,
  Users,
  Wallet,
} from 'lucide-react';
import { api } from '../../api';
import type { DashboardData, User } from '../../types';
import { formatBps, formatDateTime, formatNumber, formatVND } from '../../utils/format';
import type { ToastKind } from '../Toast';

interface DashboardTabProps {
  user: User;
  dashboard: DashboardData | null;
  onRefresh: () => Promise<void>;
  onNavigate: (tab: string) => void;
  notify: (kind: ToastKind, msg: string) => void;
}

export const DashboardTab: React.FC<DashboardTabProps> = ({
  user,
  dashboard,
  onRefresh,
  onNavigate,
  notify,
}) => {
  const [minBalance, setMinBalance] = useState('');
  const [threshold, setThreshold] = useState('');
  const [penaltyBps, setPenaltyBps] = useState('');
  const [savingConfig, setSavingConfig] = useState(false);
  const [refreshing, setRefreshing] = useState(false);

  useEffect(() => {
    if (dashboard) {
      setMinBalance(String(dashboard.min_balance));
      setThreshold(String(dashboard.maker_checker_threshold));
      setPenaltyBps(String(dashboard.penalty_rate_bps));
    }
  }, [dashboard]);

  const handleRefresh = async () => {
    setRefreshing(true);
    try {
      await onRefresh();
    } finally {
      setRefreshing(false);
    }
  };

  const handleSaveConfig = async (e: React.FormEvent) => {
    e.preventDefault();
    setSavingConfig(true);
    try {
      await api.updateConfig({
        min_balance: Number(minBalance),
        maker_checker_threshold: Number(threshold),
        penalty_rate_bps: Number(penaltyBps),
      });
      notify('success', 'Đã cập nhật cấu hình hệ thống thành công.');
      await onRefresh();
    } catch (err) {
      notify('error', err instanceof Error ? err.message : 'Không thể cập nhật cấu hình');
    } finally {
      setSavingConfig(false);
    }
  };

  if (!dashboard) {
    return (
      <div className="card">
        <p className="text-muted">Đang tải dữ liệu tổng quan...</p>
      </div>
    );
  }

  return (
    <div>
      <div className="flex-between" style={{ marginBottom: 16 }}>
        <div>
          <h2 style={{ margin: 0, fontSize: 20 }}>Tổng quan hệ thống Core Banking</h2>
          <div className="text-muted text-sm">
            Ngày nghiệp vụ hiện tại: <strong>{formatDateTime(dashboard.business_date)}</strong> ({dashboard.business_date})
          </div>
        </div>
        <button
          type="button"
          className="btn btn-secondary"
          onClick={handleRefresh}
          disabled={refreshing}
        >
          <RefreshCw size={15} />
          {refreshing ? 'Đang tải...' : 'Làm mới số liệu'}
        </button>
      </div>

      {/* GL Balance Status Banner */}
      <div
        className={`alert ${dashboard.is_gl_balanced ? 'alert-success' : 'alert-danger'}`}
        style={{ justifyContent: 'space-between', alignItems: 'center' }}
      >
        <div className="flex-row">
          {dashboard.is_gl_balanced ? (
            <CheckCircle2 size={20} />
          ) : (
            <AlertTriangle size={20} />
          )}
          <div>
            <strong>
              Trạng thái Sổ cái kép (GL):{' '}
              {dashboard.is_gl_balanced ? 'CÂN ĐỐI NỢ = CÓ' : 'CẢNH BÁO MẤT CÂN ĐỐI'}
            </strong>
            <div className="text-sm">
              Mọi giao dịch tài chính đều hạch toán kép nguyên tử trên SQLite.
            </div>
          </div>
        </div>
        <button
          type="button"
          className="btn btn-sm btn-secondary"
          onClick={() => onNavigate('gl')}
        >
          Xem Sổ cái kép
        </button>
      </div>

      {/* KPI Cards */}
      <div className="kpi-grid">
        <div className="kpi-card">
          <div className="kpi-label">
            <span>Tổng tiền gửi thanh toán</span>
            <Wallet size={17} color="#0f766e" />
          </div>
          <div className="kpi-value">{formatVND(dashboard.total_deposits)}</div>
          <div className="kpi-sub">
            {formatNumber(dashboard.total_accounts)} tài khoản thanh toán
          </div>
        </div>

        <div className="kpi-card">
          <div className="kpi-label">
            <span>Tổng tiền gửi tiết kiệm</span>
            <PiggyBank size={17} color="#1d4ed8" />
          </div>
          <div className="kpi-value">{formatVND(dashboard.total_savings)}</div>
          <div className="kpi-sub">Tiền gửi có kỳ hạn đang hiệu lực</div>
        </div>

        <div className="kpi-card">
          <div className="kpi-label">
            <span>Tổng dư nợ cho vay</span>
            <Landmark size={17} color="#7c3aed" />
          </div>
          <div className="kpi-value">{formatVND(dashboard.total_loans_outstanding)}</div>
          <div className="kpi-sub">Gốc cho vay đang lưu hành</div>
        </div>

        <div
          className="kpi-card"
          style={{ cursor: 'pointer' }}
          onClick={() => onNavigate('approvals')}
        >
          <div className="kpi-label">
            <span>Lệnh chờ duyệt (Maker–Checker)</span>
            <ClipboardCheck size={17} color="#d97706" />
          </div>
          <div className="kpi-value" style={{ color: dashboard.pending_approvals > 0 ? '#b45309' : undefined }}>
            {formatNumber(dashboard.pending_approvals)} lệnh
          </div>
          <div className="kpi-sub">
            {formatNumber(dashboard.total_customers)} khách hàng đã đăng ký
          </div>
        </div>
      </div>

      {/* Quick Shortcuts & System Config */}
      <div
        style={{
          display: 'grid',
          gridTemplateColumns: 'repeat(auto-fit, minmax(320px, 1fr))',
          gap: 16,
        }}
      >
        <div className="card">
          <div className="card-header">
            <h3 className="card-title flex-row">
              <Users size={18} color="#0f766e" />
              Truy cập nhanh nghiệp vụ
            </h3>
          </div>
          <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 10 }}>
            <button type="button" className="btn btn-secondary" onClick={() => onNavigate('accounts')}>
              Nạp / Rút / Chuyển khoản
            </button>
            <button type="button" className="btn btn-secondary" onClick={() => onNavigate('customers')}>
              Khách hàng &amp; KYC
            </button>
            <button type="button" className="btn btn-secondary" onClick={() => onNavigate('loans')}>
              Khoản vay &amp; Lịch trả nợ
            </button>
            <button type="button" className="btn btn-secondary" onClick={() => onNavigate('approvals')}>
              Hàng đợi duyệt lệnh ({dashboard.pending_approvals})
            </button>
            <button type="button" className="btn btn-secondary" onClick={() => onNavigate('savings')}>
              Tiết kiệm có kỳ hạn
            </button>
            <button type="button" className="btn btn-secondary" onClick={() => onNavigate('gl')}>
              Bảng cân đối thử (GL)
            </button>
          </div>
        </div>

        <div className="card">
          <div className="card-header">
            <h3 className="card-title flex-row">
              <Settings size={18} color="#1d4ed8" />
              Tham số nghiệp vụ hệ thống
            </h3>
            {user.role === 'ADMIN' ? (
              <span className="badge badge-info">Admin có quyền chỉnh sửa</span>
            ) : (
              <span className="badge badge-neutral">Chỉ xem</span>
            )}
          </div>

          {user.role === 'ADMIN' ? (
            <form onSubmit={handleSaveConfig}>
              <div className="form-grid">
                <div className="field">
                  <label htmlFor="cfg-min-bal">Số dư tối thiểu (VND)</label>
                  <input
                    id="cfg-min-bal"
                    className="input num"
                    type="number"
                    min={0}
                    step={1000}
                    value={minBalance}
                    onChange={(e) => setMinBalance(e.target.value)}
                  />
                </div>
                <div className="field">
                  <label htmlFor="cfg-threshold">Ngưỡng duyệt 4 mắt (VND)</label>
                  <input
                    id="cfg-threshold"
                    className="input num"
                    type="number"
                    min={0}
                    step={100000}
                    value={threshold}
                    onChange={(e) => setThreshold(e.target.value)}
                  />
                </div>
                <div className="field">
                  <label htmlFor="cfg-penalty">Phí phạt quá hạn (bps, 500 = 5%)</label>
                  <input
                    id="cfg-penalty"
                    className="input num"
                    type="number"
                    min={0}
                    step={10}
                    value={penaltyBps}
                    onChange={(e) => setPenaltyBps(e.target.value)}
                  />
                </div>
              </div>
              <button type="submit" className="btn btn-primary" disabled={savingConfig}>
                <Save size={15} />
                {savingConfig ? 'Đang lưu...' : 'Lưu cấu hình'}
              </button>
            </form>
          ) : (
            <div style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
              <div className="flex-between">
                <span className="text-muted">Số dư duy trì tối thiểu:</span>
                <strong className="num">{formatVND(dashboard.min_balance)}</strong>
              </div>
              <div className="flex-between">
                <span className="text-muted">Ngưỡng rút tiền cần Maker–Checker:</span>
                <strong className="num">{formatVND(dashboard.maker_checker_threshold)}</strong>
              </div>
              <div className="flex-between">
                <span className="text-muted">Tỷ lệ phạt quá hạn khoản vay:</span>
                <strong className="num">
                  {formatBps(dashboard.penalty_rate_bps)} ({dashboard.penalty_rate_bps} bps)
                </strong>
              </div>
            </div>
          )}
        </div>
      </div>
    </div>
  );
};
