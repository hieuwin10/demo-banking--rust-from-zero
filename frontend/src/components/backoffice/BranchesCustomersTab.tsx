import React, { useEffect, useState } from 'react';
import { Building2, Plus, RefreshCw, ShieldAlert, UserPlus } from 'lucide-react';
import { api } from '../../api';
import type { Branch, Customer, CustomerTier, KycStatus, User } from '../../types';
import {
  formatDateTime,
  formatNumber,
  formatVND,
  kycLabel,
  statusBadgeClass,
  tierBadgeClass,
} from '../../utils/format';
import { Modal } from '../Modal';
import type { ToastKind } from '../Toast';

interface BranchesCustomersTabProps {
  user: User;
  notify: (kind: ToastKind, msg: string) => void;
  onDataChanged: () => void;
}

export const BranchesCustomersTab: React.FC<BranchesCustomersTabProps> = ({
  user,
  notify,
  onDataChanged,
}) => {
  const [branches, setBranches] = useState<Branch[]>([]);
  const [customers, setCustomers] = useState<Customer[]>([]);
  const [loading, setLoading] = useState(true);
  const [search, setSearch] = useState('');

  // Create branch modal
  const [branchModal, setBranchModal] = useState(false);
  const [bCode, setBCode] = useState('');
  const [bName, setBName] = useState('');
  const [bAddress, setBAddress] = useState('');
  const [submittingBranch, setSubmittingBranch] = useState(false);

  // Create customer modal
  const [custModal, setCustModal] = useState(false);
  const [cName, setCName] = useState('');
  const [cPhone, setCPhone] = useState('');
  const [cNid, setCNid] = useState('');
  const [cBranchId, setCBranchId] = useState<number>(1);
  const [cKyc, setCKyc] = useState<KycStatus>('VERIFIED');
  const [cCreateChecking, setCCreateChecking] = useState(true);
  const [cInitialDeposit, setCInitialDeposit] = useState('0');
  const [cUsername, setCUsername] = useState('');
  const [cPassword, setCPassword] = useState('123456');
  const [submittingCust, setSubmittingCust] = useState(false);

  const loadAll = async () => {
    setLoading(true);
    try {
      const [br, cu] = await Promise.all([api.getBranches(), api.getCustomers()]);
      setBranches(br);
      setCustomers(cu);
      if (br.length > 0 && !br.some((b) => b.id === cBranchId)) {
        setCBranchId(br[0].id);
      }
    } catch (err) {
      notify('error', err instanceof Error ? err.message : 'Lỗi tải danh sách chi nhánh/khách hàng');
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    void loadAll();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const handleCreateBranch = async (e: React.FormEvent) => {
    e.preventDefault();
    setSubmittingBranch(true);
    try {
      await api.createBranch({
        code: bCode.trim(),
        name: bName.trim(),
        address: bAddress.trim(),
      });
      notify('success', `Đã tạo chi nhánh ${bName.trim()}.`);
      setBranchModal(false);
      setBCode('');
      setBName('');
      setBAddress('');
      await loadAll();
      onDataChanged();
    } catch (err) {
      notify('error', err instanceof Error ? err.message : 'Không thể tạo chi nhánh');
    } finally {
      setSubmittingBranch(false);
    }
  };

  const handleCreateCustomer = async (e: React.FormEvent) => {
    e.preventDefault();
    setSubmittingCust(true);
    try {
      await api.createCustomer({
        full_name: cName.trim(),
        phone: cPhone.trim(),
        national_id: cNid.trim(),
        branch_id: Number(cBranchId),
        kyc_status: cKyc,
        create_checking_account: cCreateChecking,
        initial_deposit: cCreateChecking ? Number(cInitialDeposit || 0) : 0,
        login_username: cUsername.trim() ? cUsername.trim() : undefined,
        login_password: cUsername.trim() ? cPassword : undefined,
      });
      notify('success', `Đã tạo hồ sơ khách hàng ${cName.trim()}.`);
      setCustModal(false);
      setCName('');
      setCPhone('');
      setCNid('');
      setCInitialDeposit('0');
      setCUsername('');
      await loadAll();
      onDataChanged();
    } catch (err) {
      notify('error', err instanceof Error ? err.message : 'Không thể tạo khách hàng');
    } finally {
      setSubmittingCust(false);
    }
  };

  const handleKycChange = async (customerId: number, status: KycStatus) => {
    try {
      await api.updateCustomerKyc(customerId, status);
      notify('success', `Đã cập nhật trạng thái KYC thành ${kycLabel(status)}.`);
      await loadAll();
    } catch (err) {
      notify('error', err instanceof Error ? err.message : 'Không thể cập nhật KYC');
    }
  };

  const handleTierChange = async (customerId: number, tier: CustomerTier) => {
    try {
      await api.updateCustomerTier(customerId, tier);
      notify('success', `Đã cập nhật hạng khách hàng thành ${tier}.`);
      await loadAll();
    } catch (err) {
      notify('error', err instanceof Error ? err.message : 'Không thể cập nhật hạng khách hàng');
    }
  };

  const filteredCustomers = customers.filter((c) => {
    const q = search.trim().toLowerCase();
    if (!q) return true;
    return (
      c.full_name.toLowerCase().includes(q) ||
      c.customer_code.toLowerCase().includes(q) ||
      c.phone.toLowerCase().includes(q) ||
      c.national_id.toLowerCase().includes(q)
    );
  });

  const canCreateCustomer = user.role === 'ADMIN' || user.role === 'MAKER';

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 18 }}>
      {/* Branches Card */}
      <div className="card">
        <div className="card-header">
          <h2 className="card-title flex-row">
            <Building2 size={18} color="#0f766e" />
            Danh sách Chi nhánh ({branches.length})
          </h2>
          <div className="flex-row">
            <button type="button" className="btn btn-secondary btn-sm" onClick={() => void loadAll()}>
              <RefreshCw size={14} /> Làm mới
            </button>
            {user.role === 'ADMIN' && (
              <button
                type="button"
                className="btn btn-primary btn-sm"
                onClick={() => setBranchModal(true)}
              >
                <Plus size={14} /> Thêm chi nhánh
              </button>
            )}
          </div>
        </div>

        <div className="table-wrap">
          <table>
            <thead>
              <tr>
                <th>Mã CN</th>
                <th>Tên chi nhánh</th>
                <th>Địa chỉ</th>
                <th className="text-right">Số khách hàng</th>
                <th className="text-right">Tổng số dư tiền gửi</th>
              </tr>
            </thead>
            <tbody>
              {branches.map((b) => (
                <tr key={b.id}>
                  <td className="mono fw-600">{b.code}</td>
                  <td className="fw-600">{b.name}</td>
                  <td>{b.address}</td>
                  <td className="text-right num">{formatNumber(b.customer_count)}</td>
                  <td className="text-right num fw-600">{formatVND(b.total_balance)}</td>
                </tr>
              ))}
              {!loading && branches.length === 0 && (
                <tr>
                  <td colSpan={5} className="text-muted" style={{ textAlign: 'center', padding: 20 }}>
                    Chưa có chi nhánh nào.
                  </td>
                </tr>
              )}
            </tbody>
          </table>
        </div>
      </div>

      {/* Customers Card */}
      <div className="card">
        <div className="card-header">
          <h2 className="card-title flex-row">
            <ShieldAlert size={18} color="#1d4ed8" />
            Khách hàng &amp; Quản lý KYC ({filteredCustomers.length})
          </h2>
          <div className="flex-row">
            <input
              className="input"
              style={{ width: 240 }}
              placeholder="Tìm tên, mã KH, SĐT, CCCD..."
              value={search}
              onChange={(e) => setSearch(e.target.value)}
            />
            {canCreateCustomer && (
              <button
                type="button"
                className="btn btn-primary btn-sm"
                onClick={() => setCustModal(true)}
              >
                <UserPlus size={14} /> Mở hồ sơ khách hàng
              </button>
            )}
          </div>
        </div>

        <div className="table-wrap">
          <table>
            <thead>
              <tr>
                <th>Mã KH</th>
                <th>Họ và tên</th>
                <th>SĐT / CCCD</th>
                <th>Chi nhánh</th>
                <th>Hạng KH</th>
                <th>Trạng thái KYC</th>
                <th>Ngày tạo</th>
                <th>Đổi trạng thái KYC</th>
              </tr>
            </thead>
            <tbody>
              {filteredCustomers.map((c) => {
                const tier = (c.tier ?? 'STANDARD') as CustomerTier;
                return (
                <tr key={c.id}>
                  <td className="mono fw-600">{c.customer_code}</td>
                  <td className="fw-600">{c.full_name}</td>
                  <td>
                    <div>{c.phone}</div>
                    <div className="text-xs text-muted mono">CCCD: {c.national_id}</div>
                  </td>
                  <td>{c.branch_name}</td>
                  <td>
                    <div className="flex-row" style={{ gap: 6 }}>
                      <span className={tierBadgeClass(tier)}>{tier}</span>
                      <select
                        className="select"
                        style={{ width: 112, padding: '4px 6px', fontSize: 12 }}
                        value={tier}
                        onChange={(e) => void handleTierChange(c.id, e.target.value as CustomerTier)}
                        aria-label={`Hạng khách hàng ${c.full_name}`}
                      >
                        <option value="STANDARD">STANDARD</option>
                        <option value="GOLD">GOLD</option>
                        <option value="VIP">VIP</option>
                      </select>
                    </div>
                  </td>
                  <td>
                    <span className={statusBadgeClass(c.kyc_status)}>{kycLabel(c.kyc_status)}</span>
                  </td>
                  <td className="text-sm text-muted">{formatDateTime(c.created_at)}</td>
                  <td>
                    <select
                      className="select"
                      style={{ minWidth: 155, padding: '5px 8px', fontSize: 12.5 }}
                      value={c.kyc_status}
                      onChange={(e) => void handleKycChange(c.id, e.target.value as KycStatus)}
                    >
                      <option value="VERIFIED">Đã xác thực (VERIFIED)</option>
                      <option value="PENDING">Chờ xác thực (PENDING)</option>
                      <option value="FROZEN">Tạm khóa (FROZEN)</option>
                    </select>
                  </td>
                </tr>
                );
              })}
              {!loading && filteredCustomers.length === 0 && (
                <tr>
                  <td colSpan={8} className="text-muted" style={{ textAlign: 'center', padding: 20 }}>
                    Không tìm thấy khách hàng phù hợp.
                  </td>
                </tr>
              )}
            </tbody>
          </table>
        </div>
      </div>

      {/* Create Branch Modal */}
      <Modal open={branchModal} title="Tạo chi nhánh mới" onClose={() => setBranchModal(false)}>
        <form onSubmit={handleCreateBranch}>
          <div className="field">
            <label htmlFor="br-code">Mã chi nhánh</label>
            <input
              id="br-code"
              className="input mono"
              placeholder="Ví dụ: DN01"
              value={bCode}
              onChange={(e) => setBCode(e.target.value)}
              required
            />
          </div>
          <div className="field">
            <label htmlFor="br-name">Tên chi nhánh</label>
            <input
              id="br-name"
              className="input"
              placeholder="Ví dụ: Chi nhánh Đà Nẵng"
              value={bName}
              onChange={(e) => setBName(e.target.value)}
              required
            />
          </div>
          <div className="field">
            <label htmlFor="br-addr">Địa chỉ</label>
            <input
              id="br-addr"
              className="input"
              placeholder="Số nhà, đường, quận/huyện, thành phố"
              value={bAddress}
              onChange={(e) => setBAddress(e.target.value)}
              required
            />
          </div>
          <div className="flex-row" style={{ justifyContent: 'flex-end', marginTop: 14 }}>
            <button type="button" className="btn btn-secondary" onClick={() => setBranchModal(false)}>
              Hủy
            </button>
            <button type="submit" className="btn btn-primary" disabled={submittingBranch}>
              {submittingBranch ? 'Đang tạo...' : 'Tạo chi nhánh'}
            </button>
          </div>
        </form>
      </Modal>

      {/* Create Customer Modal */}
      <Modal
        open={custModal}
        title="Tạo hồ sơ khách hàng mới (CIF &amp; KYC)"
        onClose={() => setCustModal(false)}
      >
        <form onSubmit={handleCreateCustomer}>
          <div className="form-grid">
            <div className="field">
              <label htmlFor="cu-name">Họ và tên khách hàng</label>
              <input
                id="cu-name"
                className="input"
                placeholder="Nguyễn Thị Lan"
                value={cName}
                onChange={(e) => setCName(e.target.value)}
                required
              />
            </div>
            <div className="field">
              <label htmlFor="cu-phone">Số điện thoại</label>
              <input
                id="cu-phone"
                className="input"
                placeholder="0901234567"
                value={cPhone}
                onChange={(e) => setCPhone(e.target.value)}
                required
              />
            </div>
            <div className="field">
              <label htmlFor="cu-nid">Số CCCD / CMND</label>
              <input
                id="cu-nid"
                className="input mono"
                placeholder="001095000123"
                value={cNid}
                onChange={(e) => setCNid(e.target.value)}
                required
              />
            </div>
            <div className="field">
              <label htmlFor="cu-branch">Chi nhánh quản lý</label>
              <select
                id="cu-branch"
                className="select"
                value={cBranchId}
                onChange={(e) => setCBranchId(Number(e.target.value))}
              >
                {branches.map((b) => (
                  <option key={b.id} value={b.id}>
                    {b.code} — {b.name}
                  </option>
                ))}
              </select>
            </div>
            <div className="field">
              <label htmlFor="cu-kyc">Trạng thái KYC</label>
              <select
                id="cu-kyc"
                className="select"
                value={cKyc}
                onChange={(e) => setCKyc(e.target.value as KycStatus)}
              >
                <option value="VERIFIED">Đã xác thực (VERIFIED)</option>
                <option value="PENDING">Chờ xác thực (PENDING)</option>
                <option value="FROZEN">Tạm khóa (FROZEN)</option>
              </select>
            </div>
          </div>

          <div className="divider" />

          <div className="field">
            <label className="flex-row" style={{ cursor: 'pointer' }}>
              <input
                type="checkbox"
                checked={cCreateChecking}
                onChange={(e) => setCCreateChecking(e.target.checked)}
              />
              <span>Mở ngay tài khoản thanh toán (CHECKING) cho khách hàng</span>
            </label>
          </div>

          {cCreateChecking && (
            <div className="field">
              <label htmlFor="cu-deposit">Số tiền nạp ban đầu (VND)</label>
              <input
                id="cu-deposit"
                className="input num"
                type="number"
                min={0}
                step={10000}
                value={cInitialDeposit}
                onChange={(e) => setCInitialDeposit(e.target.value)}
              />
            </div>
          )}

          <div className="form-grid">
            <div className="field">
              <label htmlFor="cu-user">Tên đăng nhập Internet Banking (tuỳ chọn)</label>
              <input
                id="cu-user"
                className="input mono"
                placeholder="lan.nguyen"
                value={cUsername}
                onChange={(e) => setCUsername(e.target.value)}
              />
            </div>
            <div className="field">
              <label htmlFor="cu-pass">Mật khẩu đăng nhập</label>
              <input
                id="cu-pass"
                className="input"
                type="password"
                value={cPassword}
                onChange={(e) => setCPassword(e.target.value)}
                disabled={!cUsername.trim()}
              />
            </div>
          </div>

          <div className="flex-row" style={{ justifyContent: 'flex-end', marginTop: 14 }}>
            <button type="button" className="btn btn-secondary" onClick={() => setCustModal(false)}>
              Hủy
            </button>
            <button type="submit" className="btn btn-primary" disabled={submittingCust}>
              {submittingCust ? 'Đang tạo...' : 'Tạo khách hàng'}
            </button>
          </div>
        </form>
      </Modal>
    </div>
  );
};
