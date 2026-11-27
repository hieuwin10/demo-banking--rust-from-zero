import React, { useState } from 'react';
import { CheckCircle2, KeyRound, ShieldCheck, Smartphone } from 'lucide-react';
import { api } from '../api';
import type { OtpChallengeResponse, User } from '../types';
import { formatDateTime } from '../utils/format';
import { Modal } from './Modal';
import type { ToastKind } from './Toast';

interface SecurityModalProps {
  open: boolean;
  onClose: () => void;
  user: User;
  notify: (kind: ToastKind, msg: string) => void;
}

export const SecurityModal: React.FC<SecurityModalProps> = ({
  open,
  onClose,
  user,
  notify,
}) => {
  const [tab, setTab] = useState<'password' | 'otp'>('password');

  // Change password state
  const [oldPassword, setOldPassword] = useState('');
  const [newPassword, setNewPassword] = useState('');
  const [confirmPassword, setConfirmPassword] = useState('');
  const [pwSubmitting, setPwSubmitting] = useState(false);
  const [pwStatus, setPwStatus] = useState<{ kind: 'success' | 'danger'; text: string } | null>(null);

  // OTP state
  const [purpose, setPurpose] = useState('Xác thực giao dịch giá trị cao');
  const [amount, setAmount] = useState('25000000');
  const [challenge, setChallenge] = useState<OtpChallengeResponse | null>(null);
  const [otpCode, setOtpCode] = useState('');
  const [otpLoading, setOtpLoading] = useState(false);
  const [otpVerified, setOtpVerified] = useState(false);
  const [otpError, setOtpError] = useState<string | null>(null);

  const handleChangePassword = async (e: React.FormEvent) => {
    e.preventDefault();
    setPwStatus(null);
    if (newPassword.length < 4) {
      setPwStatus({ kind: 'danger', text: 'Mật khẩu mới phải có ít nhất 4 ký tự.' });
      return;
    }
    if (newPassword !== confirmPassword) {
      setPwStatus({ kind: 'danger', text: 'Mật khẩu xác nhận không khớp.' });
      return;
    }
    setPwSubmitting(true);
    try {
      await api.changePassword({ old_password: oldPassword, new_password: newPassword });
      setPwStatus({ kind: 'success', text: 'Đổi mật khẩu thành công! Đã ghi nhận vào Audit Log.' });
      notify('success', 'Đã đổi mật khẩu thành công.');
      setOldPassword('');
      setNewPassword('');
      setConfirmPassword('');
    } catch (err) {
      const msg = err instanceof Error ? err.message : 'Đổi mật khẩu thất bại';
      setPwStatus({ kind: 'danger', text: msg });
      notify('error', msg);
    } finally {
      setPwSubmitting(false);
    }
  };

  const handleRequestOtp = async (e: React.FormEvent) => {
    e.preventDefault();
    setOtpError(null);
    setOtpVerified(false);
    setOtpLoading(true);
    try {
      const res = await api.requestOtp({
        purpose: purpose.trim() || 'Xác thực 2FA',
        amount: Number(amount || 0),
      });
      setChallenge(res);
      setOtpCode('');
      notify('info', `Đã gửi OTP giả lập: ${res.demo_otp}`);
    } catch (err) {
      const msg = err instanceof Error ? err.message : 'Không thể tạo mã OTP';
      setOtpError(msg);
      notify('error', msg);
    } finally {
      setOtpLoading(false);
    }
  };

  const handleVerifyOtp = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!challenge) return;
    setOtpError(null);
    setOtpLoading(true);
    try {
      const res = await api.verifyOtp({
        challenge_id: challenge.challenge_id,
        code: otpCode.trim(),
      });
      if (res.verified) {
        setOtpVerified(true);
        notify('success', 'Xác thực OTP 2FA thành công!');
      } else {
        setOtpError('Mã OTP không hợp lệ.');
      }
    } catch (err) {
      const msg = err instanceof Error ? err.message : 'Xác thực OTP thất bại';
      setOtpError(msg);
      notify('error', msg);
    } finally {
      setOtpLoading(false);
    }
  };

  return (
    <Modal
      open={open}
      title={`Bảo mật tài khoản & Xác thực 2FA (@${user.username})`}
      onClose={onClose}
    >
      <div className="flex-row" style={{ marginBottom: 16 }}>
        <button
          type="button"
          className={`btn btn-sm ${tab === 'password' ? 'btn-primary' : 'btn-secondary'}`}
          onClick={() => setTab('password')}
        >
          <KeyRound size={14} /> Đổi mật khẩu
        </button>
        <button
          type="button"
          className={`btn btn-sm ${tab === 'otp' ? 'btn-primary' : 'btn-secondary'}`}
          onClick={() => setTab('otp')}
        >
          <Smartphone size={14} /> Xác thực OTP 2FA (Demo)
        </button>
      </div>

      {tab === 'password' && (
        <form onSubmit={handleChangePassword}>
          {pwStatus && <div className={`alert alert-${pwStatus.kind}`}>{pwStatus.text}</div>}

          <div className="field">
            <label htmlFor="sec-old-pw">Mật khẩu hiện tại</label>
            <input
              id="sec-old-pw"
              className="input"
              type="password"
              value={oldPassword}
              onChange={(e) => setOldPassword(e.target.value)}
              required
            />
          </div>
          <div className="field">
            <label htmlFor="sec-new-pw">Mật khẩu mới</label>
            <input
              id="sec-new-pw"
              className="input"
              type="password"
              value={newPassword}
              onChange={(e) => setNewPassword(e.target.value)}
              required
            />
          </div>
          <div className="field">
            <label htmlFor="sec-conf-pw">Nhập lại mật khẩu mới</label>
            <input
              id="sec-conf-pw"
              className="input"
              type="password"
              value={confirmPassword}
              onChange={(e) => setConfirmPassword(e.target.value)}
              required
            />
          </div>

          <div className="flex-row" style={{ justifyContent: 'flex-end', marginTop: 14 }}>
            <button type="button" className="btn btn-secondary" onClick={onClose}>
              Đóng
            </button>
            <button type="submit" className="btn btn-primary" disabled={pwSubmitting}>
              {pwSubmitting ? 'Đang cập nhật...' : 'Cập nhật mật khẩu'}
            </button>
          </div>
        </form>
      )}

      {tab === 'otp' && (
        <div>
          <form onSubmit={handleRequestOtp}>
            <div className="form-grid">
              <div className="field">
                <label htmlFor="otp-purpose">Mục đích xác thực</label>
                <input
                  id="otp-purpose"
                  className="input"
                  value={purpose}
                  onChange={(e) => setPurpose(e.target.value)}
                  required
                />
              </div>
              <div className="field">
                <label htmlFor="otp-amt">Số tiền giao dịch (VND)</label>
                <input
                  id="otp-amt"
                  className="input num"
                  type="number"
                  min={0}
                  step={1000}
                  value={amount}
                  onChange={(e) => setAmount(e.target.value)}
                />
              </div>
            </div>

            <button type="submit" className="btn btn-accent" disabled={otpLoading}>
              <Smartphone size={15} /> {otpLoading ? 'Đang gửi...' : 'Yêu cầu mã OTP'}
            </button>
          </form>

          {otpError && (
            <div className="alert alert-danger" style={{ marginTop: 14, marginBottom: 0 }}>
              {otpError}
            </div>
          )}

          {challenge && (
            <div style={{ marginTop: 16 }}>
              <div className="alert alert-info">
                <Smartphone size={18} />
                <div>
                  <div>
                    <strong>Tin nhắn SMS giả lập:</strong> Mã OTP của bạn là{' '}
                    <span
                      className="mono fw-700"
                      style={{
                        background: '#ffffff',
                        padding: '2px 8px',
                        borderRadius: 6,
                        border: '1px solid #93c5fd',
                        fontSize: 15,
                      }}
                    >
                      {challenge.demo_otp}
                    </span>
                  </div>
                  <div className="text-xs" style={{ marginTop: 4 }}>
                    Mã phiên: <code className="mono">{challenge.challenge_id}</code> • Hết hạn:{' '}
                    {formatDateTime(challenge.expires_at)}
                  </div>
                </div>
              </div>

              {otpVerified ? (
                <div className="alert alert-success">
                  <CheckCircle2 size={18} />
                  <span>
                    <strong>Xác thực OTP 2FA thành công!</strong> Giao dịch đã được xác nhận hợp lệ.
                  </span>
                </div>
              ) : (
                <form onSubmit={handleVerifyOtp} className="flex-row" style={{ alignItems: 'flex-end' }}>
                  <div className="field" style={{ flex: 1, marginBottom: 0 }}>
                    <label htmlFor="otp-input">Nhập mã OTP 6 chữ số</label>
                    <input
                      id="otp-input"
                      className="input mono"
                      placeholder="Nhập 6 số OTP..."
                      value={otpCode}
                      onChange={(e) => setOtpCode(e.target.value)}
                      required
                    />
                  </div>
                  <button type="submit" className="btn btn-primary" disabled={otpLoading}>
                    <ShieldCheck size={15} /> Xác thực OTP
                  </button>
                </form>
              )}
            </div>
          )}
        </div>
      )}
    </Modal>
  );
};
