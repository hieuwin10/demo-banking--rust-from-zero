import React, { useCallback, useEffect, useState } from 'react';
import {
  CheckSquare,
  Plus,
  RefreshCw,
  Save,
  Shield,
  Unlock,
  UserCheck,
  UserCog,
  UserX,
} from 'lucide-react';
import { api } from '../../api';
import type { Branch, PermissionItem, StaffRole, StaffUser } from '../../types';
import { formatDateTime, roleLabel } from '../../utils/format';
import { Modal } from '../Modal';
import type { ToastKind } from '../Toast';

interface StaffPermissionsTabProps {
  notify: (kind: ToastKind, msg: string) => void;
}

const ROLES: StaffRole[] = ['ADMIN', 'MAKER', 'CHECKER'];

export const StaffPermissionsTab: React.FC<StaffPermissionsTabProps> = ({ notify }) => {
  const [staff, setStaff] = useState<StaffUser[]>([]);
  const [branches, setBranches] = useState<Branch[]>([]);
  const [allPermissions, setAllPermissions] = useState<PermissionItem[]>([]);
  const [selectedRole, setSelectedRole] = useState<StaffRole>('MAKER');
  const [rolePerms, setRolePerms] = useState<string[]>([]);
  const [loading, setLoading] = useState(true);
  const [savingPerms, setSavingPerms] = useState(false);
  const [togglingId, setTogglingId] = useState<number | null>(null);

  // Create Staff Modal
  const [createOpen, setCreateOpen] = useState(false);
  const [username, setUsername] = useState('');
  const [password, setPassword] = useState('123456');
  const [fullName, setFullName] = useState('');
  const [role, setRole] = useState<StaffRole>('MAKER');
  const [branchId, setBranchId] = useState<number>(1);
  const [submittingStaff, setSubmittingStaff] = useState(false);

  const loadRolePerms = useCallback(
    async (r: StaffRole) => {
      try {
        const res = await api.getRolePermissions(r);
        setRolePerms(res.permissions);
      } catch (err) {
        notify('error', err instanceof Error ? err.message : 'Lỗi tải quyền vai trò');
      }
    },
    [notify]
  );

  const loadAll = useCallback(async () => {
    setLoading(true);
    try {
      const [st, br, perms] = await Promise.all([
        api.getStaff(),
        api.getBranches(),
        api.getPermissions(),
      ]);
      setStaff(st);
      setBranches(br);
      setAllPermissions(perms);
      if (br.length > 0) {
        setBranchId((prev) => (br.some((b) => b.id === prev) ? prev : br[0].id));
      }
      await loadRolePerms(selectedRole);
    } catch (err) {
      notify('error', err instanceof Error ? err.message : 'Lỗi tải dữ liệu nhân sự & phân quyền');
    } finally {
      setLoading(false);
    }
  }, [loadRolePerms, notify, selectedRole]);

  useEffect(() => {
    void loadAll();
  }, [loadAll]);

  const handleSelectRole = (r: StaffRole) => {
    setSelectedRole(r);
    void loadRolePerms(r);
  };

  const handleTogglePerm = (code: string) => {
    setRolePerms((prev) =>
      prev.includes(code) ? prev.filter((p) => p !== code) : [...prev, code]
    );
  };

  const handleSaveRolePerms = async () => {
    setSavingPerms(true);
    try {
      const res = await api.updateRolePermissions(selectedRole, rolePerms);
      setRolePerms(res.permissions);
      notify(
        'success',
        `Đã lưu ma trận phân quyền cho vai trò ${selectedRole} (${res.permissions.length} quyền).`
      );
      await loadAll();
    } catch (err) {
      notify('error', err instanceof Error ? err.message : 'Không thể lưu phân quyền');
    } finally {
      setSavingPerms(false);
    }
  };

  const handleToggleActive = async (member: StaffUser) => {
    setTogglingId(member.id);
    try {
      const updated = await api.updateStaff(member.id, { is_active: !member.is_active });
      notify(
        'success',
        `Tài khoản ${updated.username} đã chuyển sang trạng thái ${updated.is_active ? 'Hoạt động' : 'Vô hiệu hóa'}.`
      );
      await loadAll();
    } catch (err) {
      notify('error', err instanceof Error ? err.message : 'Không thể cập nhật trạng thái nhân viên');
    } finally {
      setTogglingId(null);
    }
  };

  const handleUnlock = async (member: StaffUser) => {
    setTogglingId(member.id);
    try {
      await api.unlockUser(member.id);
      notify('success', `Đã mở khóa đăng nhập cho tài khoản ${member.username}.`);
      await loadAll();
    } catch (err) {
      notify('error', err instanceof Error ? err.message : 'Không thể mở khóa tài khoản');
    } finally {
      setTogglingId(null);
    }
  };

  const handleCreateStaff = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!username.trim() || !fullName.trim() || !password) {
      notify('error', 'Vui lòng điền đầy đủ thông tin nhân viên.');
      return;
    }
    setSubmittingStaff(true);
    try {
      const created = await api.createStaff({
        username: username.trim(),
        password,
        full_name: fullName.trim(),
        role,
        branch_id: Number(branchId),
      });
      notify('success', `Đã tạo nhân viên ${created.username} (${created.role}).`);
      setCreateOpen(false);
      setUsername('');
      setFullName('');
      setPassword('123456');
      await loadAll();
    } catch (err) {
      notify('error', err instanceof Error ? err.message : 'Không thể tạo nhân viên mới');
    } finally {
      setSubmittingStaff(false);
    }
  };

  // Group permissions by group_name
  const groupedPerms = allPermissions.reduce<Record<string, PermissionItem[]>>((acc, p) => {
    const key = p.group_name || 'Khác';
    if (!acc[key]) acc[key] = [];
    acc[key].push(p);
    return acc;
  }, {});

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 18 }}>
      {/* Staff Directory */}
      <div className="card">
        <div className="card-header">
          <div>
            <h2 className="card-title flex-row">
              <UserCog size={18} color="#0f766e" />
              Danh sách Nhân sự Ngân hàng ({staff.length})
            </h2>
            <div className="text-sm text-muted">
              Quản lý tài khoản nhân viên, chi nhánh công tác và khóa/mở khóa truy cập tức thời.
            </div>
          </div>

          <div className="flex-row">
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
              onClick={() => setCreateOpen(true)}
            >
              <Plus size={14} /> Tạo nhân viên mới
            </button>
          </div>
        </div>

        <div className="table-wrap">
          <table>
            <thead>
              <tr>
                <th>Username</th>
                <th>Họ và tên</th>
                <th>Vai trò</th>
                <th>Chi nhánh</th>
                <th>Quyền hiệu lực</th>
                <th>Trạng thái</th>
                <th>Ngày tạo</th>
                <th className="text-right">Thao tác</th>
              </tr>
            </thead>
            <tbody>
              {staff.map((m) => (
                <tr key={m.id}>
                  <td className="mono fw-700">{m.username}</td>
                  <td className="fw-600">{m.full_name}</td>
                  <td>
                    <span className="badge badge-info">{roleLabel(m.role)}</span>
                  </td>
                  <td>{m.branch_name ?? 'Toàn hệ thống'}</td>
                  <td className="num text-sm">{m.permissions?.length ?? 0} quyền</td>
                  <td>
                    <div className="flex-row" style={{ gap: 6 }}>
                      <span className={`badge ${m.is_active ? 'badge-success' : 'badge-danger'}`}>
                        {m.is_active ? 'Hoạt động' : 'Đã khóa'}
                      </span>
                      {m.locked_until && (
                        <span className="badge badge-warning">
                          Tạm khóa đăng nhập ({m.failed_login_attempts ?? 5} lần sai)
                        </span>
                      )}
                    </div>
                  </td>
                  <td className="text-sm text-muted">{formatDateTime(m.created_at)}</td>
                  <td className="text-right">
                    <div className="flex-row" style={{ justifyContent: 'flex-end' }}>
                      {m.locked_until && (
                        <button
                          type="button"
                          className="btn btn-accent btn-sm"
                          disabled={togglingId === m.id}
                          onClick={() => void handleUnlock(m)}
                        >
                          <Unlock size={14} /> Mở khóa
                        </button>
                      )}
                      <button
                        type="button"
                        className={`btn btn-sm ${m.is_active ? 'btn-secondary' : 'btn-primary'}`}
                        disabled={togglingId === m.id}
                        onClick={() => void handleToggleActive(m)}
                      >
                        {m.is_active ? (
                          <>
                            <UserX size={14} /> Vô hiệu hóa
                          </>
                        ) : (
                          <>
                            <UserCheck size={14} /> Kích hoạt lại
                          </>
                        )}
                      </button>
                    </div>
                  </td>
                </tr>
              ))}
              {!loading && staff.length === 0 && (
                <tr>
                  <td colSpan={8} className="text-muted" style={{ textAlign: 'center', padding: 20 }}>
                    Chưa có nhân viên nào.
                  </td>
                </tr>
              )}
            </tbody>
          </table>
        </div>
      </div>

      {/* RBAC Role Permission Matrix */}
      <div className="card">
        <div className="card-header">
          <div>
            <h2 className="card-title flex-row">
              <Shield size={18} color="#1d4ed8" />
              Ma trận phân quyền theo vai trò (RBAC)
            </h2>
            <div className="text-sm text-muted">
              Chọn vai trò để cấu hình tập quyền nghiệp vụ chi tiết. Thay đổi có hiệu lực ngay với API Backend.
            </div>
          </div>

          <div className="flex-row">
            {ROLES.map((r) => (
              <button
                key={r}
                type="button"
                className={`btn btn-sm ${selectedRole === r ? 'btn-accent' : 'btn-secondary'}`}
                onClick={() => handleSelectRole(r)}
              >
                {r}
              </button>
            ))}
            <button
              type="button"
              className="btn btn-primary btn-sm"
              disabled={savingPerms}
              onClick={() => void handleSaveRolePerms()}
            >
              <Save size={14} /> {savingPerms ? 'Đang lưu...' : `Lưu quyền ${selectedRole}`}
            </button>
          </div>
        </div>

        <div
          style={{
            display: 'grid',
            gridTemplateColumns: 'repeat(auto-fit, minmax(270px, 1fr))',
            gap: 14,
          }}
        >
          {Object.entries(groupedPerms).map(([group, items]) => (
            <div
              key={group}
              style={{
                border: '1px solid var(--border)',
                borderRadius: 10,
                padding: '12px 14px',
                background: 'var(--surface-subtle)',
              }}
            >
              <div
                className="flex-row fw-700"
                style={{ fontSize: 13, marginBottom: 10, color: '#0f172a' }}
              >
                <CheckSquare size={15} color="#0f766e" />
                <span>{group}</span>
              </div>

              <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
                {items.map((perm) => {
                  const checked = rolePerms.includes(perm.code);
                  return (
                    <label
                      key={perm.code}
                      style={{
                        display: 'flex',
                        alignItems: 'flex-start',
                        gap: 8,
                        cursor: 'pointer',
                        fontSize: 13,
                      }}
                    >
                      <input
                        type="checkbox"
                        checked={checked}
                        onChange={() => handleTogglePerm(perm.code)}
                        style={{ marginTop: 3 }}
                      />
                      <div>
                        <div className="mono fw-600" style={{ fontSize: 12.5 }}>
                          {perm.code}
                        </div>
                        <div className="text-xs text-muted">{perm.description}</div>
                      </div>
                    </label>
                  );
                })}
              </div>
            </div>
          ))}
        </div>
      </div>

      {/* Create Staff Modal */}
      <Modal
        open={createOpen}
        title="Tạo tài khoản nhân viên mới"
        onClose={() => setCreateOpen(false)}
      >
        <form onSubmit={handleCreateStaff}>
          <div className="form-grid">
            <div className="field">
              <label htmlFor="st-username">Tên đăng nhập</label>
              <input
                id="st-username"
                className="input mono"
                placeholder="Ví dụ: teller2"
                value={username}
                onChange={(e) => setUsername(e.target.value)}
                required
              />
            </div>
            <div className="field">
              <label htmlFor="st-password">Mật khẩu khởi tạo</label>
              <input
                id="st-password"
                className="input"
                type="password"
                value={password}
                onChange={(e) => setPassword(e.target.value)}
                required
              />
            </div>
            <div className="field">
              <label htmlFor="st-fullname">Họ và tên nhân viên</label>
              <input
                id="st-fullname"
                className="input"
                placeholder="Ví dụ: Lê Thị Giao Dịch"
                value={fullName}
                onChange={(e) => setFullName(e.target.value)}
                required
              />
            </div>
            <div className="field">
              <label htmlFor="st-role">Vai trò RBAC</label>
              <select
                id="st-role"
                className="select"
                value={role}
                onChange={(e) => setRole(e.target.value as StaffRole)}
              >
                <option value="MAKER">Giao dịch viên (MAKER)</option>
                <option value="CHECKER">Kiểm soát viên (CHECKER)</option>
                <option value="ADMIN">Quản trị viên (ADMIN)</option>
              </select>
            </div>
            <div className="field">
              <label htmlFor="st-branch">Chi nhánh công tác</label>
              <select
                id="st-branch"
                className="select"
                value={branchId}
                onChange={(e) => setBranchId(Number(e.target.value))}
              >
                {branches.map((b) => (
                  <option key={b.id} value={b.id}>
                    {b.code} — {b.name}
                  </option>
                ))}
              </select>
            </div>
          </div>

          <div className="flex-row" style={{ justifyContent: 'flex-end', marginTop: 14 }}>
            <button
              type="button"
              className="btn btn-secondary"
              onClick={() => setCreateOpen(false)}
            >
              Hủy
            </button>
            <button type="submit" className="btn btn-primary" disabled={submittingStaff}>
              {submittingStaff ? 'Đang tạo...' : 'Tạo nhân viên'}
            </button>
          </div>
        </form>
      </Modal>
    </div>
  );
};
