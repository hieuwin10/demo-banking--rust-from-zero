import React, { useCallback, useEffect, useState } from 'react';
import {
  CreditCard,
  ListOrdered,
  Lock,
  Plus,
  RefreshCw,
  Save,
  ShoppingBag,
  Unlock,
  WalletCards,
} from 'lucide-react';
import { api } from '../../api';
import type { Account, Card, CardTransaction, User } from '../../types';
import {
  formatDateTime,
  formatMoney,
  formatVND,
  statusBadgeClass,
} from '../../utils/format';
import { Modal } from '../Modal';
import type { ToastKind } from '../Toast';

interface CardsOverdraftTabProps {
  user: User;
  notify: (kind: ToastKind, msg: string) => void;
  onDataChanged: () => void;
}

export const CardsOverdraftTab: React.FC<CardsOverdraftTabProps> = ({
  user,
  notify,
  onDataChanged,
}) => {
  const [cards, setCards] = useState<Card[]>([]);
  const [accounts, setAccounts] = useState<Account[]>([]);
  const [overdraftEdits, setOverdraftEdits] = useState<Record<number, string>>({});
  const [loading, setLoading] = useState(true);

  // Issue card form
  const [issueAccId, setIssueAccId] = useState<number>(0);
  const [cardType, setCardType] = useState<'DEBIT' | 'CREDIT'>('CREDIT');
  const [creditLimit, setCreditLimit] = useState('20000000');
  const [issuing, setIssuing] = useState(false);

  // Spend modal
  const [spendCard, setSpendCard] = useState<Card | null>(null);
  const [spendAmount, setSpendAmount] = useState('2500000');
  const [spendMerchant, setSpendMerchant] = useState('Dien May Xanh');
  const [spending, setSpending] = useState(false);

  // Card transactions modal
  const [txCard, setTxCard] = useState<Card | null>(null);
  const [cardTxs, setCardTxs] = useState<CardTransaction[]>([]);
  const [loadingTxs, setLoadingTxs] = useState(false);

  const [savingOdId, setSavingOdId] = useState<number | null>(null);

  const loadAll = useCallback(async () => {
    setLoading(true);
    try {
      const [cList, aList] = await Promise.all([api.getCards(), api.getAccounts()]);
      setCards(cList);
      setAccounts(aList);
      if (aList.length > 0) {
        setIssueAccId((prev) => (aList.some((a) => a.id === prev) ? prev : aList[0].id));
      }
      const odMap: Record<number, string> = {};
      aList.forEach((a) => {
        odMap[a.id] = String(a.overdraft_limit ?? 0);
      });
      setOverdraftEdits(odMap);
    } catch (err) {
      notify('error', err instanceof Error ? err.message : 'Lỗi tải danh sách thẻ & tài khoản');
    } finally {
      setLoading(false);
    }
  }, [notify]);

  useEffect(() => {
    void loadAll();
  }, [loadAll]);

  const handleIssueCard = async (e: React.FormEvent) => {
    e.preventDefault();
    setIssuing(true);
    try {
      const created = await api.issueCard({
        account_id: Number(issueAccId),
        card_type: cardType,
        credit_limit: cardType === 'CREDIT' ? Number(creditLimit || 0) : 0,
      });
      notify('success', `Đã phát hành thẻ ${created.card_type} (${created.card_number}).`);
      await loadAll();
      onDataChanged();
    } catch (err) {
      notify('error', err instanceof Error ? err.message : 'Không thể phát hành thẻ');
    } finally {
      setIssuing(false);
    }
  };

  const handleToggleCardStatus = async (c: Card) => {
    const nextStatus = c.status === 'ACTIVE' ? 'LOCKED' : 'ACTIVE';
    try {
      await api.updateCardStatus(c.id, nextStatus);
      notify('success', `Thẻ ${c.card_number} đã chuyển trạng thái ${nextStatus}.`);
      await loadAll();
    } catch (err) {
      notify('error', err instanceof Error ? err.message : 'Không thể đổi trạng thái thẻ');
    }
  };

  const handleSpendSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!spendCard) return;
    const amt = Number(spendAmount);
    if (!amt || amt <= 0) {
      notify('error', 'Số tiền chi tiêu phải lớn hơn 0.');
      return;
    }
    setSpending(true);
    try {
      await api.spendCard(spendCard.id, {
        amount: amt,
        merchant: spendMerchant.trim() || 'POS Merchant',
      });
      notify(
        'success',
        `Giao dịch thẻ ${formatVND(amt)} tại "${spendMerchant.trim()}" thành công.`
      );
      setSpendCard(null);
      await loadAll();
      onDataChanged();
    } catch (err) {
      notify('error', err instanceof Error ? err.message : 'Giao dịch thẻ thất bại');
    } finally {
      setSpending(false);
    }
  };

  const openCardTxs = async (c: Card) => {
    setTxCard(c);
    setCardTxs([]);
    setLoadingTxs(true);
    try {
      const list = await api.getCardTransactions(c.id);
      setCardTxs(list);
    } catch (err) {
      notify('error', err instanceof Error ? err.message : 'Không thể tải lịch sử giao dịch thẻ');
    } finally {
      setLoadingTxs(false);
    }
  };

  const handleSaveOverdraft = async (acc: Account) => {
    const raw = overdraftEdits[acc.id] ?? '0';
    const val = Number(raw);
    if (Number.isNaN(val) || val < 0) {
      notify('error', 'Hạn mức thấu chi phải >= 0.');
      return;
    }
    setSavingOdId(acc.id);
    try {
      await api.updateOverdraftLimit(acc.id, val);
      notify('success', `Đã cập nhật hạn mức thấu chi TK ${acc.account_number}: ${formatVND(val)}.`);
      await loadAll();
      onDataChanged();
    } catch (err) {
      notify('error', err instanceof Error ? err.message : 'Không thể cập nhật hạn mức thấu chi');
    } finally {
      setSavingOdId(null);
    }
  };

  const canManageOverdraft = user.role === 'ADMIN' || user.role === 'CHECKER';

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 18 }}>
      <div className="flex-between">
        <div>
          <h2 style={{ margin: 0, fontSize: 20 }} className="flex-row">
            <CreditCard size={20} color="#0f766e" />
            Quản lý Thẻ (Debit / Credit) &amp; Hạn mức Thấu chi (Overdraft)
          </h2>
          <div className="text-sm text-muted">
            Phát hành thẻ ghi nợ/tín dụng, khóa thẻ tức thời, mô phỏng quẹt thẻ POS và cấp hạn mức thấu chi.
          </div>
        </div>
        <button
          type="button"
          className="btn btn-secondary btn-sm"
          onClick={() => void loadAll()}
          disabled={loading}
        >
          <RefreshCw size={14} /> Làm mới
        </button>
      </div>

      {/* Issue Card Form */}
      <div className="card">
        <div className="card-header">
          <h3 className="card-title flex-row">
            <Plus size={17} color="#0f766e" />
            Phát hành thẻ mới
          </h3>
        </div>
        <form onSubmit={handleIssueCard}>
          <div className="form-grid">
            <div className="field">
              <label htmlFor="card-acc">Tài khoản liên kết</label>
              <select
                id="card-acc"
                className="select"
                value={issueAccId}
                onChange={(e) => setIssueAccId(Number(e.target.value))}
              >
                {accounts.map((a) => (
                  <option key={a.id} value={a.id}>
                    {a.account_number} [{a.currency ?? 'VND'}] — {a.customer_name}
                  </option>
                ))}
              </select>
            </div>
            <div className="field">
              <label htmlFor="card-type">Loại thẻ</label>
              <select
                id="card-type"
                className="select"
                value={cardType}
                onChange={(e) => setCardType(e.target.value as 'DEBIT' | 'CREDIT')}
              >
                <option value="CREDIT">Thẻ Tín dụng (CREDIT)</option>
                <option value="DEBIT">Thẻ Ghi nợ (DEBIT)</option>
              </select>
            </div>
            {cardType === 'CREDIT' && (
              <div className="field">
                <label htmlFor="card-limit">Hạn mức tín dụng (VND)</label>
                <input
                  id="card-limit"
                  className="input num"
                  type="number"
                  min={1000000}
                  step={1000000}
                  value={creditLimit}
                  onChange={(e) => setCreditLimit(e.target.value)}
                  required
                />
              </div>
            )}
          </div>
          <button
            type="submit"
            className="btn btn-primary"
            disabled={issuing || accounts.length === 0}
          >
            <CreditCard size={15} /> {issuing ? 'Đang phát hành...' : 'Phát hành thẻ'}
          </button>
        </form>
      </div>

      {/* Cards List */}
      <div className="card">
        <div className="card-header">
          <h3 className="card-title flex-row">
            <WalletCards size={18} color="#1d4ed8" />
            Danh sách thẻ đã phát hành ({cards.length})
          </h3>
        </div>

        <div className="table-wrap">
          <table>
            <thead>
              <tr>
                <th>Số thẻ</th>
                <th>Loại thẻ</th>
                <th>Chủ thẻ / TK liên kết</th>
                <th className="text-right">Hạn mức tín dụng</th>
                <th className="text-right">Đã chi tiêu</th>
                <th>Trạng thái</th>
                <th className="text-right">Thao tác</th>
              </tr>
            </thead>
            <tbody>
              {cards.map((c) => (
                <tr key={c.id}>
                  <td className="mono fw-700">{c.card_number}</td>
                  <td>
                    <span className={`badge ${c.card_type === 'CREDIT' ? 'badge-info' : 'badge-neutral'}`}>
                      {c.card_type}
                    </span>
                  </td>
                  <td>
                    <div className="fw-600">{c.customer_name}</div>
                    <div className="text-xs text-muted mono">TK: {c.account_number}</div>
                  </td>
                  <td className="text-right num">
                    {c.card_type === 'CREDIT' ? formatVND(c.credit_limit) : 'Theo số dư TK'}
                  </td>
                  <td className="text-right num fw-700" style={{ color: '#0f766e' }}>
                    {formatVND(c.credit_used)}
                  </td>
                  <td>
                    <span className={statusBadgeClass(c.status)}>{c.status}</span>
                  </td>
                  <td className="text-right">
                    <div className="flex-row" style={{ justifyContent: 'flex-end' }}>
                      <button
                        type="button"
                        className="btn btn-primary btn-sm"
                        disabled={c.status !== 'ACTIVE'}
                        onClick={() => {
                          setSpendCard(c);
                          setSpendAmount('2500000');
                          setSpendMerchant('Dien May Xanh');
                        }}
                      >
                        <ShoppingBag size={13} /> Chi tiêu
                      </button>
                      <button
                        type="button"
                        className="btn btn-secondary btn-sm"
                        onClick={() => void openCardTxs(c)}
                      >
                        <ListOrdered size={13} /> Lịch sử GD
                      </button>
                      <button
                        type="button"
                        className="btn btn-secondary btn-sm"
                        onClick={() => void handleToggleCardStatus(c)}
                      >
                        {c.status === 'ACTIVE' ? (
                          <>
                            <Lock size={13} /> Khóa thẻ
                          </>
                        ) : (
                          <>
                            <Unlock size={13} /> Mở thẻ
                          </>
                        )}
                      </button>
                    </div>
                  </td>
                </tr>
              ))}
              {!loading && cards.length === 0 && (
                <tr>
                  <td colSpan={7} className="text-muted" style={{ textAlign: 'center', padding: 20 }}>
                    Chưa có thẻ nào được phát hành.
                  </td>
                </tr>
              )}
            </tbody>
          </table>
        </div>
      </div>

      {/* Overdraft Management */}
      <div className="card">
        <div className="card-header">
          <div>
            <h3 className="card-title">Quản lý Hạn mức Thấu chi (Overdraft Limit)</h3>
            <div className="text-sm text-muted">
              Khi hạn mức thấu chi &gt; 0, tài khoản VND được phép chi âm tối đa đến mức thấu chi đã cấp.
            </div>
          </div>
        </div>

        <div className="table-wrap">
          <table>
            <thead>
              <tr>
                <th>Số tài khoản</th>
                <th>Khách hàng</th>
                <th>Tiền tệ</th>
                <th className="text-right">Số dư hiện tại</th>
                <th className="text-right">Hạn mức thấu chi (VND)</th>
                {canManageOverdraft && <th className="text-right">Thao tác</th>}
              </tr>
            </thead>
            <tbody>
              {accounts.map((acc) => (
                <tr key={acc.id}>
                  <td className="mono fw-700">{acc.account_number}</td>
                  <td className="fw-600">{acc.customer_name}</td>
                  <td>
                    <span className="badge badge-info mono">{acc.currency ?? 'VND'}</span>
                  </td>
                  <td
                    className="text-right num fw-700"
                    style={{ color: acc.balance < 0 ? '#b91c1c' : '#0f766e' }}
                  >
                    {formatMoney(acc.balance, acc.currency)}
                  </td>
                  <td className="text-right">
                    {canManageOverdraft ? (
                      <input
                        className="input num text-right"
                        style={{ width: 155, padding: '4px 8px' }}
                        type="number"
                        min={0}
                        step={500000}
                        value={overdraftEdits[acc.id] ?? String(acc.overdraft_limit ?? 0)}
                        onChange={(e) =>
                          setOverdraftEdits((prev) => ({ ...prev, [acc.id]: e.target.value }))
                        }
                        aria-label={`Hạn mức thấu chi ${acc.account_number}`}
                      />
                    ) : (
                      formatVND(acc.overdraft_limit ?? 0)
                    )}
                  </td>
                  {canManageOverdraft && (
                    <td className="text-right">
                      <button
                        type="button"
                        className="btn btn-primary btn-sm"
                        disabled={savingOdId === acc.id}
                        onClick={() => void handleSaveOverdraft(acc)}
                      >
                        <Save size={13} /> Lưu thấu chi
                      </button>
                    </td>
                  )}
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </div>

      {/* Spend Modal */}
      <Modal
        open={Boolean(spendCard)}
        title={`Thanh toán thẻ ${spendCard?.card_number ?? ''} (${spendCard?.card_type ?? ''})`}
        onClose={() => setSpendCard(null)}
      >
        {spendCard && (
          <form onSubmit={handleSpendSubmit}>
            <div className="field">
              <label htmlFor="sp-merchant">Đơn vị chấp nhận thẻ (Merchant)</label>
              <input
                id="sp-merchant"
                className="input"
                value={spendMerchant}
                onChange={(e) => setSpendMerchant(e.target.value)}
                required
              />
            </div>
            <div className="field">
              <label htmlFor="sp-amt">Số tiền chi tiêu (VND)</label>
              <input
                id="sp-amt"
                className="input num"
                type="number"
                min={1000}
                step={1000}
                value={spendAmount}
                onChange={(e) => setSpendAmount(e.target.value)}
                required
              />
            </div>
            <div className="flex-row" style={{ justifyContent: 'flex-end', marginTop: 14 }}>
              <button
                type="button"
                className="btn btn-secondary"
                onClick={() => setSpendCard(null)}
              >
                Hủy
              </button>
              <button type="submit" className="btn btn-primary" disabled={spending}>
                {spending ? 'Đang thanh toán...' : 'Xác nhận chi tiêu'}
              </button>
            </div>
          </form>
        )}
      </Modal>

      {/* Card Transactions Modal */}
      <Modal
        open={Boolean(txCard)}
        title={`Lịch sử giao dịch thẻ ${txCard?.card_number ?? ''}`}
        onClose={() => setTxCard(null)}
        size="lg"
      >
        {loadingTxs ? (
          <p className="text-muted">Đang tải lịch sử giao dịch thẻ...</p>
        ) : (
          <div className="table-wrap">
            <table>
              <thead>
                <tr>
                  <th>ID</th>
                  <th>Đơn vị chấp nhận thẻ (Merchant)</th>
                  <th className="text-right">Số tiền</th>
                  <th>Thời gian</th>
                </tr>
              </thead>
              <tbody>
                {cardTxs.map((tx) => (
                  <tr key={tx.id}>
                    <td className="mono fw-700">#{tx.id}</td>
                    <td className="fw-600">{tx.merchant}</td>
                    <td className="text-right num fw-700">{formatVND(tx.amount)}</td>
                    <td className="text-sm text-muted">{formatDateTime(tx.created_at)}</td>
                  </tr>
                ))}
                {cardTxs.length === 0 && (
                  <tr>
                    <td colSpan={4} className="text-muted" style={{ textAlign: 'center', padding: 18 }}>
                      Chưa có giao dịch chi tiêu nào trên thẻ này.
                    </td>
                  </tr>
                )}
              </tbody>
            </table>
          </div>
        )}
      </Modal>
    </div>
  );
};
