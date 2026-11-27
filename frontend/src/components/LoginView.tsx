import React, { useState } from 'react';
import {
  Building2,
  CheckCircle2,
  Landmark,
  LogIn,
  ShieldCheck,
  UserCheck,
  Users,
} from 'lucide-react';
import { api } from '../api';
import type { LoginResponse } from '../types';

interface LoginViewProps {
  onSuccess: (res: LoginResponse) => void;
}

const BACKOFFICE_DEMOS = [
  { username: 'admin', label: 'admin', sub: 'Quản trị hệ thống (Admin)' },
  { username: 'maker', label: 'maker', sub: 'Giao dịch viên (Maker)' },
  { username: 'checker', label: 'checker', sub: 'Kiểm soát viên (Checker)' },
];

const IBANKING_DEMOS = [
  { username: 'an.nguyen', label: 'an.nguyen', sub: 'Nguyễn Văn An — TK 100001' },
  { username: 'binh.tran', label: 'binh.tran', sub: 'Trần Thị Bình — TK 100002' },
];

export const LoginView: React.FC<LoginViewProps> = ({ onSuccess }) => {
  const [username, setUsername] = useState('');
  const [password, setPassword] = useState('');
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const doLogin = async (u: string, p: string) => {
    setError(null);
    setLoading(true);
    try {
      const res = await api.login(u.trim(), p);
      onSuccess(res);
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Đăng nhập thất bại');
    } finally {
      setLoading(false);
    }
  };

  const handleSubmit = (e: React.FormEvent) => {
    e.preventDefault();
    if (!username.trim() || !password) {
      setError('Vui lòng nhập tên đăng nhập và mật khẩu.');
      return;
    }
    void doLogin(username, password);
  };

  return (
    <div className="login-page">
      <div className="login-shell">
        <div className="login-brand">
          <div>
            <div className="flex-row" style={{ gap: 10 }}>
              <div className="bo-logo-icon">
                <Landmark size={20} />
              </div>
              <div>
                <div style={{ fontWeight: 800, fontSize: 16 }}>VietCore Bank</div>
                <div style={{ fontSize: 12, color: '#94a3b8' }}>
                  Fineract / Mifos X Inspired Core Banking
                </div>
              </div>
            </div>

            <h1>Hệ thống Core Banking &amp; Internet Banking</h1>
            <p style={{ color: '#cbd5e1', margin: 0, fontSize: 13.5 }}>
              Nền tảng ngân hàng lõi chuẩn kế toán kép, kiểm soát 4 mắt và giao dịch khách hàng thời gian thực.
            </p>

            <ul className="login-features">
              <li>
                <CheckCircle2 size={16} color="#2dd4bf" />
                <span>Sổ cái kép (Double-Entry GL): Tổng Nợ = Tổng Có</span>
              </li>
              <li>
                <CheckCircle2 size={16} color="#2dd4bf" />
                <span>Phê duyệt 4 mắt (Maker–Checker) &amp; Idempotency</span>
              </li>
              <li>
                <CheckCircle2 size={16} color="#2dd4bf" />
                <span>Chốt ngày cuối ngày (EOD) &amp; dự thu lãi tiết kiệm</span>
              </li>
              <li>
                <CheckCircle2 size={16} color="#2dd4bf" />
                <span>Cho vay (Phẳng / Dư nợ giảm dần) &amp; Lịch trả nợ</span>
              </li>
            </ul>
          </div>

          <div
            style={{
              borderTop: '1px solid rgba(255,255,255,0.12)',
              paddingTop: 14,
              fontSize: 12,
              color: '#94a3b8',
            }}
          >
            Tất cả tài khoản demo sử dụng mật khẩu mặc định: <strong className="mono" style={{ color: '#fff' }}>123456</strong>
          </div>
        </div>

        <div className="login-panel">
          <div>
            <h2 style={{ margin: '0 0 4px', fontSize: 21 }}>Đăng nhập hệ thống</h2>
            <p className="text-muted text-sm" style={{ margin: 0 }}>
              Chọn cổng đăng nhập nhanh hoặc nhập thông tin tài khoản của bạn.
            </p>
          </div>

          {error && (
            <div className="alert alert-danger" style={{ marginBottom: 0 }}>
              <span>{error}</span>
            </div>
          )}

          <form onSubmit={handleSubmit}>
            <div className="field">
              <label htmlFor="login-username">Tên đăng nhập</label>
              <input
                id="login-username"
                className="input"
                type="text"
                placeholder="Ví dụ: maker, checker, an.nguyen..."
                value={username}
                onChange={(e) => setUsername(e.target.value)}
                autoComplete="username"
              />
            </div>

            <div className="field">
              <label htmlFor="login-password">Mật khẩu</label>
              <input
                id="login-password"
                className="input"
                type="password"
                placeholder="Nhập mật khẩu (demo: 123456)"
                value={password}
                onChange={(e) => setPassword(e.target.value)}
                autoComplete="current-password"
              />
            </div>

            <button
              type="submit"
              className="btn btn-primary btn-lg"
              style={{ width: '100%' }}
              disabled={loading}
            >
              <LogIn size={17} />
              {loading ? 'Đang đăng nhập...' : 'Đăng nhập'}
            </button>
          </form>

          <div className="demo-group">
            <div className="demo-group-title">
              <ShieldCheck size={14} color="#0f766e" />
              Cổng Backoffice (Nhân viên ngân hàng)
            </div>
            <div className="demo-buttons">
              {BACKOFFICE_DEMOS.map((d) => (
                <button
                  key={d.username}
                  type="button"
                  className="demo-btn"
                  disabled={loading}
                  onClick={() => doLogin(d.username, '123456')}
                >
                  <strong className="mono">{d.label}</strong>
                  <span>{d.sub}</span>
                </button>
              ))}
            </div>
          </div>

          <div className="demo-group">
            <div className="demo-group-title">
              <Users size={14} color="#1d4ed8" />
              Cổng Internet Banking (Khách hàng)
            </div>
            <div className="demo-buttons">
              {IBANKING_DEMOS.map((d) => (
                <button
                  key={d.username}
                  type="button"
                  className="demo-btn"
                  disabled={loading}
                  onClick={() => doLogin(d.username, '123456')}
                >
                  <strong className="mono" style={{ display: 'flex', alignItems: 'center', gap: 5 }}>
                    <UserCheck size={13} color="#1d4ed8" />
                    {d.label}
                  </strong>
                  <span>{d.sub}</span>
                </button>
              ))}
            </div>
          </div>

          <div className="flex-row text-xs text-muted" style={{ justifyContent: 'center' }}>
            <Building2 size={13} />
            <span>Mật khẩu demo: 123456 • Dữ liệu kế toán lưu trữ an toàn bằng SQLite ACID</span>
          </div>
        </div>
      </div>
    </div>
  );
};
