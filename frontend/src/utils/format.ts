export function formatVND(amount: number | null | undefined): string {
  if (amount === null || amount === undefined || Number.isNaN(amount)) {
    return '0 ₫';
  }
  return `${new Intl.NumberFormat('vi-VN').format(Math.trunc(amount))} ₫`;
}

export function formatNumber(amount: number | null | undefined): string {
  if (amount === null || amount === undefined || Number.isNaN(amount)) {
    return '0';
  }
  return new Intl.NumberFormat('vi-VN').format(Math.trunc(amount));
}

export function formatBps(bps: number | null | undefined): string {
  if (bps === null || bps === undefined || Number.isNaN(bps)) {
    return '0%';
  }
  return `${(bps / 100).toFixed(2).replace('.', ',')}%`;
}

export function formatDateTime(value: string | null | undefined): string {
  if (!value) return '—';
  // Handle YYYY-MM-DD directly or ISO timestamp
  if (/^\d{4}-\d{2}-\d{2}$/.test(value)) {
    const [y, m, d] = value.split('-');
    return `${d}/${m}/${y}`;
  }
  const parsed = new Date(value);
  if (Number.isNaN(parsed.getTime())) return value;
  return parsed.toLocaleString('vi-VN', {
    day: '2-digit',
    month: '2-digit',
    year: 'numeric',
    hour: '2-digit',
    minute: '2-digit',
  });
}

export function newIdempotencyKey(prefix = 'TX'): string {
  if (typeof crypto !== 'undefined' && typeof crypto.randomUUID === 'function') {
    return `${prefix}-${crypto.randomUUID()}`;
  }
  return `${prefix}-${Date.now()}-${Math.random().toString(36).slice(2, 10)}`;
}

export function roleLabel(role: string): string {
  switch (role) {
    case 'ADMIN':
      return 'Quản trị viên (Admin)';
    case 'MAKER':
      return 'Giao dịch viên (Maker)';
    case 'CHECKER':
      return 'Kiểm soát viên (Checker)';
    case 'CUSTOMER':
      return 'Khách hàng';
    default:
      return role;
  }
}

export function kycLabel(status: string): string {
  switch (status) {
    case 'VERIFIED':
      return 'Đã xác thực (KYC)';
    case 'PENDING':
      return 'Chờ xác thực';
    case 'FROZEN':
      return 'Tạm khóa (Frozen)';
    default:
      return status;
  }
}

export function statusBadgeClass(status: string): string {
  const s = (status || '').toUpperCase();
  if (['ACTIVE', 'VERIFIED', 'APPROVED', 'COMPLETED', 'PAID', 'PAID_OFF', 'CREDIT', 'IN'].includes(s)) {
    return 'badge badge-success';
  }
  if (['PENDING', 'PENDING_APPROVAL', 'PENDING_DISBURSEMENT', 'UNPAID', 'PARTIAL'].includes(s)) {
    return 'badge badge-warning';
  }
  if (['FROZEN', 'REJECTED', 'OVERDUE', 'CLOSED_EARLY', 'DEBIT', 'OUT', 'FAILED'].includes(s)) {
    return 'badge badge-danger';
  }
  if (['CLOSED', 'MATURED'].includes(s)) {
    return 'badge badge-neutral';
  }
  return 'badge badge-info';
}

export function loanStatusLabel(status: string): string {
  switch (status) {
    case 'PENDING':
      return 'Chờ lập lịch / giải ngân';
    case 'PENDING_DISBURSEMENT':
      return 'Chờ duyệt giải ngân';
    case 'ACTIVE':
      return 'Đang vay';
    case 'PAID_OFF':
      return 'Đã tất toán';
    case 'REJECTED':
      return 'Từ chối';
    default:
      return status;
  }
}

export function approvalTypeLabel(reqType: string): string {
  switch (reqType) {
    case 'LARGE_WITHDRAWAL':
      return 'Rút tiền giá trị lớn';
    case 'LOAN_DISBURSEMENT':
      return 'Giải ngân khoản vay';
    default:
      return reqType;
  }
}

export function approvalStatusLabel(status: string): string {
  switch (status) {
    case 'PENDING':
      return 'Chờ duyệt';
    case 'APPROVED':
      return 'Đã duyệt';
    case 'REJECTED':
      return 'Từ chối';
    default:
      return status;
  }
}

export function savingsStatusLabel(status: string): string {
  switch (status) {
    case 'ACTIVE':
      return 'Đang gửi';
    case 'CLOSED':
      return 'Đã tất toán';
    default:
      return status;
  }
}

export function glTypeLabel(t: string): string {
  switch (t) {
    case 'ASSET':
      return 'Tài sản (Asset)';
    case 'LIABILITY':
      return 'Nợ phải trả (Liability)';
    case 'EQUITY':
      return 'Vốn chủ sở hữu (Equity)';
    case 'INCOME':
      return 'Thu nhập (Income)';
    case 'EXPENSE':
      return 'Chi phí (Expense)';
    default:
      return t;
  }
}

export function formatMoney(amount: number | null | undefined, currency = 'VND'): string {
  const cur = (currency || 'VND').toUpperCase();
  if (cur === 'VND') {
    return formatVND(amount);
  }
  if (amount === null || amount === undefined || Number.isNaN(amount)) {
    return `0 ${cur}`;
  }
  return `${new Intl.NumberFormat('vi-VN').format(Math.trunc(amount))} ${cur}`;
}

export function tierBadgeClass(tier: string | undefined): string {
  const t = (tier || 'STANDARD').toUpperCase();
  if (t === 'VIP') return 'badge badge-warning';
  if (t === 'GOLD') return 'badge badge-info';
  return 'badge badge-neutral';
}
