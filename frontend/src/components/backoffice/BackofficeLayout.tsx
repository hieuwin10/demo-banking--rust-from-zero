import React, { useCallback, useEffect, useState } from 'react';
import {
  BookOpenCheck,
  Building2,
  CalendarDays,
  ClipboardCheck,
  Coins,
  Cpu,
  CreditCard,
  FastForward,
  FileSearch,
  FileSpreadsheet,
  KeyRound,
  Landmark,
  LayoutDashboard,
  LogOut,
  PiggyBank,
  Receipt,
  ShieldAlert,
  UserCog,
  Wallet,
} from 'lucide-react';
import { api } from '../../api';
import type { DashboardData, User } from '../../types';
import { formatDateTime, formatVND, roleLabel } from '../../utils/format';
import { NotificationBell } from '../NotificationBell';
import { SecurityModal } from '../SecurityModal';
import type { ToastKind } from '../Toast';
import { AccountsTab } from './AccountsTab';
import { AmlTab } from './AmlTab';
import { ApprovalsTab } from './ApprovalsTab';
import { AuditLogTab } from './AuditLogTab';
import { BranchesCustomersTab } from './BranchesCustomersTab';
import { CardsOverdraftTab } from './CardsOverdraftTab';
import { DashboardTab } from './DashboardTab';
import { EngineMonitorTab } from './EngineMonitorTab';
import { FxFeesLimitsTab } from './FxFeesLimitsTab';
import { GeneralLedgerTab } from './GeneralLedgerTab';
import { LoansTab } from './LoansTab';
import { PaymentsPayrollTab } from './PaymentsPayrollTab';
import { ReportsTab } from './ReportsTab';
import { SavingsTab } from './SavingsTab';
import { StaffPermissionsTab } from './StaffPermissionsTab';

interface BackofficeLayoutProps {
  user: User;
  onLogout: () => void;
  notify: (kind: ToastKind, msg: string) => void;
}

type BoTab =
  | 'dashboard'
  | 'customers'
  | 'accounts'
  | 'savings'
  | 'loans'
  | 'approvals'
  | 'gl'
  | 'fx'
  | 'cards'
  | 'payments'
  | 'aml'
  | 'reports'
  | 'engine'
  | 'audit'
  | 'staff';

function hasAnyPermission(user: User, requiredAny: string[]): boolean {
  if (!user.permissions || user.permissions.length === 0) return true;
  return requiredAny.some((p) => user.permissions!.includes(p));
}

export const BackofficeLayout: React.FC<BackofficeLayoutProps> = ({
  user,
  onLogout,
  notify,
}) => {
  const [activeTab, setActiveTab] = useState<BoTab>('dashboard');
  const [dashboard, setDashboard] = useState<DashboardData | null>(null);
  const [runningEod, setRunningEod] = useState(false);
  const [securityOpen, setSecurityOpen] = useState(false);

  const loadDashboard = useCallback(async () => {
    try {
      const data = await api.getDashboard();
      setDashboard(data);
    } catch (err) {
      notify('error', err instanceof Error ? err.message : 'Không thể tải trạng thái hệ thống');
    }
  }, [notify]);

  useEffect(() => {
    void loadDashboard();
  }, [loadDashboard]);

  const handleRunEod = async (days: number) => {
    setRunningEod(true);
    try {
      const res = await api.runEod(days);
      notify(
        'success',
        `Chốt ngày +${days} ngày thành công! Ngày nghiệp vụ mới: ${formatDateTime(res.business_date)}. Dự thu lãi tiết kiệm: ${formatVND(res.total_interest_accrued)} (${res.savings_updated} sổ), kỳ vay quá hạn: ${res.overdue_installments}.`
      );
      await loadDashboard();
    } catch (err) {
      notify('error', err instanceof Error ? err.message : 'Chốt ngày (EOD) thất bại');
    } finally {
      setRunningEod(false);
    }
  };

  const allNavItems: Array<{
    id: BoTab;
    label: string;
    icon: React.ReactNode;
    badge?: number;
    requiredAny: string[];
  }> = [
    {
      id: 'dashboard',
      label: 'Tổng quan',
      icon: <LayoutDashboard size={17} />,
      requiredAny: ['dashboard.read'],
    },
    {
      id: 'customers',
      label: 'Chi nhánh & Khách hàng',
      icon: <Building2 size={17} />,
      requiredAny: ['customers.manage', 'customers.kyc', 'branches.manage'],
    },
    {
      id: 'accounts',
      label: 'Tài khoản & Giao dịch',
      icon: <Wallet size={17} />,
      requiredAny: ['accounts.read', 'accounts.deposit', 'accounts.withdraw', 'transfers.create'],
    },
    {
      id: 'savings',
      label: 'Tiết kiệm có kỳ hạn',
      icon: <PiggyBank size={17} />,
      requiredAny: ['savings.manage'],
    },
    {
      id: 'loans',
      label: 'Khoản vay & Lịch trả nợ',
      icon: <Landmark size={17} />,
      requiredAny: ['loans.manage'],
    },
    {
      id: 'approvals',
      label: 'Duyệt lệnh (Maker–Checker)',
      icon: <ClipboardCheck size={17} />,
      badge: dashboard?.pending_approvals ?? 0,
      requiredAny: ['approvals.decide', 'accounts.withdraw', 'loans.manage'],
    },
    {
      id: 'gl',
      label: 'Sổ cái kép (GL)',
      icon: <BookOpenCheck size={17} />,
      requiredAny: ['gl.read'],
    },
    {
      id: 'fx',
      label: 'Ngoại tệ, Phí & Hạn mức',
      icon: <Coins size={17} />,
      requiredAny: ['config.manage', 'customers.manage', 'accounts.deposit', 'transfers.create', 'dashboard.read'],
    },
    {
      id: 'cards',
      label: 'Thẻ & Thấu chi',
      icon: <CreditCard size={17} />,
      requiredAny: ['accounts.read', 'accounts.deposit', 'transfers.create'],
    },
    {
      id: 'payments',
      label: 'Thanh toán & Chi lương',
      icon: <Receipt size={17} />,
      requiredAny: ['transfers.create', 'accounts.deposit', 'dashboard.read'],
    },
    {
      id: 'aml',
      label: 'Chống gian lận AML',
      icon: <ShieldAlert size={17} />,
      requiredAny: ['approvals.decide', 'audit.read', 'dashboard.read'],
    },
    {
      id: 'reports',
      label: 'Báo cáo & Xuất file',
      icon: <FileSpreadsheet size={17} />,
      requiredAny: ['gl.read', 'dashboard.read'],
    },
    {
      id: 'engine',
      label: 'Hiệu năng lõi',
      icon: <Cpu size={17} />,
      requiredAny: ['engine.benchmark', 'dashboard.read'],
    },
    {
      id: 'audit',
      label: 'Audit Log',
      icon: <FileSearch size={17} />,
      requiredAny: ['audit.read', 'audit.verify'],
    },
    {
      id: 'staff',
      label: 'Nhân sự & Phân quyền',
      icon: <UserCog size={17} />,
      requiredAny: ['staff.manage'],
    },
  ];

  const navItems = allNavItems.filter((item) => hasAnyPermission(user, item.requiredAny));
  const canRunEod = hasAnyPermission(user, ['eod.run']);

  return (
    <div className="bo-layout">
      <aside className="bo-sidebar">
        <div className="bo-logo">
          <div className="bo-logo-icon">
            <Landmark size={19} />
          </div>
          <div>
            <div style={{ fontWeight: 800, fontSize: 15, color: '#fff' }}>VietCore Bank</div>
            <div style={{ fontSize: 11, color: '#94a3b8' }}>Backoffice Core Portal</div>
          </div>
        </div>

        {navItems.map((item) => (
          <button
            key={item.id}
            type="button"
            className={`bo-nav-btn ${activeTab === item.id ? 'active' : ''}`}
            onClick={() => setActiveTab(item.id)}
          >
            <span className="bo-nav-left">
              {item.icon}
              <span>{item.label}</span>
            </span>
            {item.badge !== undefined && item.badge > 0 && (
              <span className="bo-nav-count">{item.badge}</span>
            )}
          </button>
        ))}
      </aside>

      <div className="bo-main">
        <header className="bo-topbar">
          <div className="bo-topbar-left">
            <div className="badge badge-info" style={{ padding: '6px 11px', fontSize: 12.5 }}>
              <CalendarDays size={14} />
              <span>
                Ngày nghiệp vụ:{' '}
                <strong>
                  {dashboard ? formatDateTime(dashboard.business_date) : '...'}
                </strong>
              </span>
            </div>

            {canRunEod && (
              <div className="flex-row" style={{ gap: 6 }}>
                <button
                  type="button"
                  className="btn btn-secondary btn-sm"
                  disabled={runningEod}
                  onClick={() => void handleRunEod(1)}
                >
                  <FastForward size={14} /> Chốt ngày +1 ngày
                </button>
                <button
                  type="button"
                  className="btn btn-primary btn-sm"
                  disabled={runningEod}
                  onClick={() => void handleRunEod(30)}
                >
                  <FastForward size={14} /> Chốt ngày (EOD) +30 ngày
                </button>
              </div>
            )}
          </div>

          <div className="bo-topbar-right">
            <NotificationBell notify={notify} />
            <div style={{ textAlign: 'right' }}>
              <div className="fw-700" style={{ fontSize: 13.5 }}>{user.full_name}</div>
              <div className="flex-row" style={{ justifyContent: 'flex-end', gap: 6 }}>
                <span className="badge badge-success">{roleLabel(user.role)}</span>
                {user.branch_name && (
                  <span className="badge badge-neutral">{user.branch_name}</span>
                )}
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

        <main className="bo-content">
          {activeTab === 'dashboard' && (
            <DashboardTab
              user={user}
              dashboard={dashboard}
              onRefresh={loadDashboard}
              onNavigate={(tab) => setActiveTab(tab as BoTab)}
              notify={notify}
            />
          )}
          {activeTab === 'customers' && (
            <BranchesCustomersTab
              user={user}
              notify={notify}
              onDataChanged={() => void loadDashboard()}
            />
          )}
          {activeTab === 'accounts' && (
            <AccountsTab
              user={user}
              dashboard={dashboard}
              notify={notify}
              onDataChanged={() => void loadDashboard()}
            />
          )}
          {activeTab === 'savings' && (
            <SavingsTab notify={notify} onDataChanged={() => void loadDashboard()} />
          )}
          {activeTab === 'loans' && (
            <LoansTab
              user={user}
              notify={notify}
              onDataChanged={() => void loadDashboard()}
            />
          )}
          {activeTab === 'approvals' && (
            <ApprovalsTab
              user={user}
              notify={notify}
              onDataChanged={() => void loadDashboard()}
            />
          )}
          {activeTab === 'gl' && <GeneralLedgerTab notify={notify} />}
          {activeTab === 'fx' && (
            <FxFeesLimitsTab
              user={user}
              notify={notify}
              onDataChanged={() => void loadDashboard()}
            />
          )}
          {activeTab === 'cards' && (
            <CardsOverdraftTab
              user={user}
              notify={notify}
              onDataChanged={() => void loadDashboard()}
            />
          )}
          {activeTab === 'payments' && (
            <PaymentsPayrollTab
              user={user}
              notify={notify}
              onDataChanged={() => void loadDashboard()}
            />
          )}
          {activeTab === 'aml' && <AmlTab user={user} notify={notify} />}
          {activeTab === 'reports' && <ReportsTab notify={notify} />}
          {activeTab === 'engine' && <EngineMonitorTab user={user} notify={notify} />}
          {activeTab === 'audit' && <AuditLogTab user={user} notify={notify} />}
          {activeTab === 'staff' && <StaffPermissionsTab notify={notify} />}
        </main>
      </div>
      <SecurityModal
        open={securityOpen}
        onClose={() => setSecurityOpen(false)}
        user={user}
        notify={notify}
      />
    </div>
  );
};
