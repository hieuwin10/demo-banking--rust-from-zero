import type {
  Account,
  AccountEntry,
  AccountLookup,
  AmlAlert,
  ApprovalRequest,
  AuditLogEntry,
  AuditVerifyResult,
  BalanceSheetReport,
  BillPayment,
  BlacklistEntry,
  Branch,
  Card,
  CardTransaction,
  Customer,
  CustomerTier,
  DashboardData,
  DepositResponse,
  EngineBenchmarkResult,
  EngineMetrics,
  EodResponse,
  FeeSchedule,
  FxRate,
  FxTrade,
  GlJournal,
  IncomeStatementReport,
  KycStatus,
  Loan,
  LoanMethod,
  LoanScheduleItem,
  LoginResponse,
  NotificationItem,
  NplReport,
  NplSummary,
  OtpChallengeResponse,
  OtpVerifyResponse,
  PayrollBatch,
  PermissionItem,
  RolePermissionsResponse,
  SavingsDeposit,
  StaffRole,
  StaffUser,
  StandingOrder,
  SystemConfig,
  TransactionLimit,
  TransferResponse,
  TrialBalanceResponse,
  User,
  WithdrawResponse,
} from './types';

const TOKEN_KEY = 'core_bank_token';

export function getStoredToken(): string | null {
  return localStorage.getItem(TOKEN_KEY);
}

export function setStoredToken(token: string | null): void {
  if (token) {
    localStorage.setItem(TOKEN_KEY, token);
  } else {
    localStorage.removeItem(TOKEN_KEY);
  }
}

export class ApiError extends Error {
  status: number;
  constructor(status: number, message: string) {
    super(message);
    this.status = status;
  }
}

async function request<T>(
  path: string,
  options: RequestInit & { extraHeaders?: Record<string, string> } = {}
): Promise<T> {
  const token = getStoredToken();
  const headers: Record<string, string> = {
    'Content-Type': 'application/json',
    ...(options.extraHeaders || {}),
  };
  if (token) {
    headers['Authorization'] = `Bearer ${token}`;
  }

  const res = await fetch(path, {
    ...options,
    headers: {
      ...headers,
      ...(options.headers as Record<string, string> | undefined),
    },
  });

  const text = await res.text();
  let parsed: unknown = null;
  if (text) {
    try {
      parsed = JSON.parse(text);
    } catch {
      parsed = text;
    }
  }

  if (!res.ok) {
    let msg = `Lỗi HTTP ${res.status}`;
    if (parsed && typeof parsed === 'object') {
      const obj = parsed as Record<string, unknown>;
      if (typeof obj.error === 'string' && obj.error) msg = obj.error;
      else if (typeof obj.message === 'string' && obj.message) msg = obj.message;
    } else if (typeof parsed === 'string' && parsed.trim()) {
      msg = parsed;
    }
    throw new ApiError(res.status, msg);
  }

  return parsed as T;
}

export const api = {
  // Auth
  login: (username: string, password: string) =>
    request<LoginResponse>('/api/auth/login', {
      method: 'POST',
      body: JSON.stringify({ username, password }),
    }),
  me: () => request<User>('/api/auth/me'),
  logout: () => request<{ ok: boolean }>('/api/auth/logout', { method: 'POST' }),

  // Dashboard & System
  getDashboard: () => request<DashboardData>('/api/dashboard'),
  runEod: (days: number) =>
    request<EodResponse>('/api/system/eod', {
      method: 'POST',
      body: JSON.stringify({ days }),
    }),
  updateConfig: (payload: Partial<SystemConfig>) =>
    request<SystemConfig>('/api/system/config', {
      method: 'PATCH',
      body: JSON.stringify(payload),
    }),

  // Branches & Customers
  getBranches: () => request<Branch[]>('/api/branches'),
  createBranch: (payload: { code: string; name: string; address: string }) =>
    request<Branch>('/api/branches', {
      method: 'POST',
      body: JSON.stringify(payload),
    }),
  getCustomers: () => request<Customer[]>('/api/customers'),
  createCustomer: (payload: {
    full_name: string;
    phone: string;
    national_id: string;
    branch_id: number;
    kyc_status?: KycStatus;
    create_checking_account?: boolean;
    initial_deposit?: number;
    login_username?: string;
    login_password?: string;
  }) =>
    request<Customer>('/api/customers', {
      method: 'POST',
      body: JSON.stringify(payload),
    }),
  updateCustomerKyc: (customerId: number, kyc_status: KycStatus) =>
    request<Customer>(`/api/customers/${customerId}/kyc`, {
      method: 'PATCH',
      body: JSON.stringify({ kyc_status }),
    }),

  // Accounts & Transactions
  getAccounts: () => request<Account[]>('/api/accounts'),
  lookupAccount: (accountNumber: string) =>
    request<AccountLookup>(`/api/accounts/lookup/${encodeURIComponent(accountNumber.trim())}`),
  getAccountEntries: (accountId: number) =>
    request<AccountEntry[]>(`/api/accounts/${accountId}/entries`),
  deposit: (accountId: number, amount: number, description?: string) =>
    request<DepositResponse>(`/api/accounts/${accountId}/deposit`, {
      method: 'POST',
      body: JSON.stringify({ amount, description: description || undefined }),
    }),
  withdraw: (accountId: number, amount: number, description?: string) =>
    request<WithdrawResponse>(`/api/accounts/${accountId}/withdraw`, {
      method: 'POST',
      body: JSON.stringify({ amount, description: description || undefined }),
    }),
  transfer: (payload: {
    from_account_number: string;
    to_account_number: string;
    amount: number;
    description?: string;
    idempotency_key: string;
  }) =>
    request<TransferResponse>('/api/transfers', {
      method: 'POST',
      extraHeaders: { 'Idempotency-Key': payload.idempotency_key },
      body: JSON.stringify(payload),
    }),

  // Savings
  getSavings: () => request<SavingsDeposit[]>('/api/savings'),
  openSavings: (payload: {
    source_account_id: number;
    principal: number;
    term_months: number;
  }) =>
    request<SavingsDeposit>('/api/savings', {
      method: 'POST',
      body: JSON.stringify(payload),
    }),
  closeSavings: (savingsId: number) =>
    request<SavingsDeposit>(`/api/savings/${savingsId}/close`, {
      method: 'POST',
    }),

  // Loans
  getLoans: () => request<Loan[]>('/api/loans'),
  createLoan: (payload: {
    customer_id: number;
    disbursement_account_id: number;
    principal: number;
    annual_rate_bps: number;
    term_months: number;
    method: LoanMethod;
  }) =>
    request<Loan>('/api/loans', {
      method: 'POST',
      body: JSON.stringify(payload),
    }),
  requestDisbursement: (loanId: number) =>
    request<{ status: string; approval_id: number }>(
      `/api/loans/${loanId}/request-disbursement`,
      { method: 'POST' }
    ),
  getLoanSchedule: (loanId: number) =>
    request<LoanScheduleItem[]>(`/api/loans/${loanId}/schedule`),
  repayLoan: (loanId: number, account_id?: number) =>
    request<unknown>(`/api/loans/${loanId}/repay`, {
      method: 'POST',
      body: JSON.stringify(account_id ? { account_id } : {}),
    }),

  // Approvals (Maker-Checker)
  getApprovals: () => request<ApprovalRequest[]>('/api/approvals'),
  approveRequest: (id: number) =>
    request<ApprovalRequest>(`/api/approvals/${id}/approve`, { method: 'POST' }),
  rejectRequest: (id: number, reason: string) =>
    request<ApprovalRequest>(`/api/approvals/${id}/reject`, {
      method: 'POST',
      body: JSON.stringify({ reason }),
    }),

  // General Ledger
  getTrialBalance: () => request<TrialBalanceResponse>('/api/gl/trial-balance'),
  getJournals: () => request<GlJournal[]>('/api/gl/journals'),

  // Wave 1: High-Speed RAM Engine & WAL
  getEngineMetrics: () => request<EngineMetrics>('/api/engine/metrics'),
  runEngineBenchmark: (tx_count = 1_000_000) =>
    request<EngineBenchmarkResult>('/api/engine/benchmark', {
      method: 'POST',
      body: JSON.stringify({ tx_count }),
    }),

  // Wave 1: Immutable Audit Log
  getAuditLogs: (params?: { action?: string; username?: string; limit?: number }) => {
    const qs = new URLSearchParams();
    if (params?.action) qs.set('action', params.action);
    if (params?.username) qs.set('username', params.username);
    qs.set('limit', String(params?.limit ?? 100));
    return request<AuditLogEntry[]>(`/api/audit-logs?${qs.toString()}`);
  },
  verifyAuditLogs: () => request<AuditVerifyResult>('/api/audit-logs/verify'),

  // Wave 1: Staff & RBAC Permissions
  getStaff: () => request<StaffUser[]>('/api/admin/staff'),
  createStaff: (payload: {
    username: string;
    password: string;
    full_name: string;
    role: StaffRole;
    branch_id: number;
  }) =>
    request<StaffUser>('/api/admin/staff', {
      method: 'POST',
      body: JSON.stringify(payload),
    }),
  updateStaff: (
    id: number,
    payload: {
      full_name?: string;
      role?: StaffRole;
      branch_id?: number;
      is_active?: boolean;
      permission_overrides?: Array<{ code: string; granted: boolean }>;
    }
  ) =>
    request<StaffUser>(`/api/admin/staff/${id}`, {
      method: 'PATCH',
      body: JSON.stringify(payload),
    }),
  getPermissions: () => request<PermissionItem[]>('/api/admin/permissions'),
  getRolePermissions: (role: string) =>
    request<RolePermissionsResponse>(`/api/admin/roles/${encodeURIComponent(role)}/permissions`),
  updateRolePermissions: (role: string, permissions: string[]) =>
    request<RolePermissionsResponse>(`/api/admin/roles/${encodeURIComponent(role)}/permissions`, {
      method: 'PUT',
      body: JSON.stringify({ permissions }),
    }),

  // Wave 2: Multi-Currency & FX
  getFxRates: () => request<FxRate[]>('/api/fx/rates'),
  updateFxRate: (code: string, payload: { buy_rate: number; sell_rate: number }) =>
    request<FxRate>(`/api/fx/rates/${encodeURIComponent(code)}`, {
      method: 'PUT',
      body: JSON.stringify(payload),
    }),
  createAccount: (payload: {
    customer_id: number;
    currency?: string;
    initial_deposit?: number;
  }) =>
    request<Account>('/api/accounts', {
      method: 'POST',
      body: JSON.stringify(payload),
    }),
  exchangeFx: (payload: {
    from_account_id: number;
    to_account_id: number;
    from_amount: number;
  }) =>
    request<FxTrade>('/api/fx/exchange', {
      method: 'POST',
      body: JSON.stringify(payload),
    }),
  getFxTrades: () => request<FxTrade[]>('/api/fx/trades'),

  // Wave 2: Fee Schedules, Customer Tiers & Limits
  getFees: () => request<FeeSchedule[]>('/api/fees'),
  updateFee: (
    code: string,
    payload: { flat_fee: number; rate_bps: number; min_fee: number; max_fee: number }
  ) =>
    request<FeeSchedule>(`/api/fees/${encodeURIComponent(code)}`, {
      method: 'PUT',
      body: JSON.stringify(payload),
    }),
  updateCustomerTier: (id: number, tier: CustomerTier) =>
    request<Customer>(`/api/customers/${id}/tier`, {
      method: 'PATCH',
      body: JSON.stringify({ tier }),
    }),
  getLimits: () => request<TransactionLimit[]>('/api/limits'),
  updateLimit: (id: number, payload: { per_tx_limit: number; daily_limit: number }) =>
    request<TransactionLimit>(`/api/limits/${id}`, {
      method: 'PUT',
      body: JSON.stringify(payload),
    }),

  // Wave 2: Security (Password, OTP 2FA, Unlock)
  changePassword: (payload: { old_password: string; new_password: string }) =>
    request<{ ok?: boolean; message?: string }>('/api/auth/change-password', {
      method: 'POST',
      body: JSON.stringify(payload),
    }),
  requestOtp: (payload: { purpose: string; amount: number }) =>
    request<OtpChallengeResponse>('/api/auth/otp/request', {
      method: 'POST',
      body: JSON.stringify(payload),
    }),
  verifyOtp: (payload: { challenge_id: string; code: string }) =>
    request<OtpVerifyResponse>('/api/auth/otp/verify', {
      method: 'POST',
      body: JSON.stringify(payload),
    }),
  unlockUser: (id: number) =>
    request<{ ok?: boolean }>(`/api/admin/users/${id}/unlock`, {
      method: 'POST',
    }),

  // Wave 3: Cards, Overdraft, NPL, Standing Orders, Bills, Corporate Payroll
  getCards: () => request<Card[]>('/api/cards'),
  issueCard: (payload: {
    account_id: number;
    card_type: 'DEBIT' | 'CREDIT';
    credit_limit?: number;
  }) =>
    request<Card>('/api/cards', {
      method: 'POST',
      body: JSON.stringify(payload),
    }),
  updateCardStatus: (id: number, status: 'ACTIVE' | 'LOCKED') =>
    request<Card>(`/api/cards/${id}/status`, {
      method: 'PATCH',
      body: JSON.stringify({ status }),
    }),
  spendCard: (id: number, payload: { amount: number; merchant: string }) =>
    request<unknown>(`/api/cards/${id}/spend`, {
      method: 'POST',
      body: JSON.stringify(payload),
    }),
  getCardTransactions: (id: number) =>
    request<CardTransaction[]>(`/api/cards/${id}/transactions`),
  updateOverdraftLimit: (accountId: number, overdraft_limit: number) =>
    request<Account>(`/api/accounts/${accountId}/overdraft`, {
      method: 'PATCH',
      body: JSON.stringify({ overdraft_limit }),
    }),
  getNplSummary: () => request<NplSummary>('/api/loans/npl-summary'),
  getStandingOrders: () => request<StandingOrder[]>('/api/standing-orders'),
  createStandingOrder: (payload: {
    from_account_id: number;
    to_account_number: string;
    amount: number;
    frequency_days: number;
    next_run_date?: string;
    description?: string;
  }) =>
    request<StandingOrder>('/api/standing-orders', {
      method: 'POST',
      body: JSON.stringify(payload),
    }),
  deleteStandingOrder: (id: number) =>
    request<unknown>(`/api/standing-orders/${id}`, {
      method: 'DELETE',
    }),
  getBills: () => request<BillPayment[]>('/api/bills'),
  payBill: (payload: {
    account_id: number;
    provider: string;
    bill_code: string;
    amount: number;
  }) =>
    request<BillPayment>('/api/bills/pay', {
      method: 'POST',
      body: JSON.stringify(payload),
    }),
  getPayrollBatches: () => request<PayrollBatch[]>('/api/corporate/payroll'),
  runCorporatePayroll: (payload: {
    source_account_id: number;
    batch_name: string;
    csv_content: string;
  }) =>
    request<PayrollBatch>('/api/corporate/payroll', {
      method: 'POST',
      body: JSON.stringify(payload),
    }),

  // Wave 4: AML, Blacklist, Notifications, Reports & CSV Export
  getBlacklist: () => request<BlacklistEntry[]>('/api/aml/blacklist'),
  addBlacklist: (payload: {
    entry_type: 'ACCOUNT_NUMBER' | 'NATIONAL_ID';
    value: string;
    reason: string;
  }) =>
    request<BlacklistEntry>('/api/aml/blacklist', {
      method: 'POST',
      body: JSON.stringify(payload),
    }),
  deleteBlacklist: (id: number) =>
    request<unknown>(`/api/aml/blacklist/${id}`, { method: 'DELETE' }),
  getAmlAlerts: (status?: string) => {
    const qs = status ? `?status=${encodeURIComponent(status)}` : '';
    return request<AmlAlert[]>(`/api/aml/alerts${qs}`);
  },
  updateAmlAlert: (id: number, payload: { status: 'OPEN' | 'REVIEWED' | 'DISMISSED'; note?: string }) =>
    request<AmlAlert>(`/api/aml/alerts/${id}`, {
      method: 'PATCH',
      body: JSON.stringify(payload),
    }),

  getNotifications: async (): Promise<NotificationItem[]> => {
    const res = await request<
      NotificationItem[] | { notifications?: NotificationItem[]; items?: NotificationItem[] }
    >('/api/notifications');
    if (Array.isArray(res)) return res;
    if (res && Array.isArray(res.notifications)) return res.notifications;
    if (res && Array.isArray(res.items)) return res.items;
    return [];
  },
  markNotificationRead: (id: number) =>
    request<unknown>(`/api/notifications/${id}/read`, { method: 'POST' }),
  markAllNotificationsRead: () =>
    request<unknown>('/api/notifications/read-all', { method: 'POST' }),

  getBalanceSheet: () => request<BalanceSheetReport>('/api/reports/balance-sheet'),
  getIncomeStatement: () => request<IncomeStatementReport>('/api/reports/income-statement'),
  getNplReport: () => request<NplReport>('/api/reports/npl'),
};

export async function downloadAccountEntriesCsv(
  accountId: number,
  accountNumber: string
): Promise<void> {
  const token = getStoredToken();
  const res = await fetch(`/api/accounts/${accountId}/entries.csv`, {
    headers: token ? { Authorization: `Bearer ${token}` } : {},
  });
  if (!res.ok) {
    throw new ApiError(res.status, `Không thể tải sao kê CSV (HTTP ${res.status})`);
  }
  const blob = await res.blob();
  const url = URL.createObjectURL(blob);
  const a = document.createElement('a');
  a.href = url;
  a.download = `sao-ke-${accountNumber}.csv`;
  document.body.appendChild(a);
  a.click();
  a.remove();
  URL.revokeObjectURL(url);
}
