import React, { useCallback, useEffect, useState } from 'react';
import {
  ArrowLeftRight,
  Coins,
  Plus,
  RefreshCw,
  Save,
  Shield,
  SlidersHorizontal,
} from 'lucide-react';
import { api } from '../../api';
import type {
  Account,
  Customer,
  CustomerTier,
  FeeSchedule,
  FxRate,
  FxTrade,
  TransactionLimit,
  User,
} from '../../types';
import {
  formatDateTime,
  formatMoney,
  formatNumber,
  formatVND,
  tierBadgeClass,
} from '../../utils/format';
import type { ToastKind } from '../Toast';

interface FxFeesLimitsTabProps {
  user: User;
  notify: (kind: ToastKind, msg: string) => void;
  onDataChanged: () => void;
}

export const FxFeesLimitsTab: React.FC<FxFeesLimitsTabProps> = ({
  user,
  notify,
  onDataChanged,
}) => {
  const [rates, setRates] = useState<FxRate[]>([]);
  const [rateEdits, setRateEdits] = useState<Record<string, { buy_rate: string; sell_rate: string }>>({});
  const [trades, setTrades] = useState<FxTrade[]>([]);
  const [accounts, setAccounts] = useState<Account[]>([]);
  const [customers, setCustomers] = useState<Customer[]>([]);
  const [fees, setFees] = useState<FeeSchedule[]>([]);
  const [feeEdits, setFeeEdits] = useState<
    Record<string, { flat_fee: string; rate_bps: string; min_fee: string; max_fee: string }>
  >({});
  const [limits, setLimits] = useState<TransactionLimit[]>([]);
  const [limitEdits, setLimitEdits] = useState<
    Record<number, { per_tx_limit: string; daily_limit: string }>
  >({});

  const [loading, setLoading] = useState(true);
  const [savingKey, setSavingKey] = useState<string | null>(null);

  // Open multi-currency account form
  const [newAccCustId, setNewAccCustId] = useState<number>(0);
  const [newAccCurrency, setNewAccCurrency] = useState<'USD' | 'EUR' | 'VND'>('USD');
  const [newAccDeposit, setNewAccDeposit] = useState('0');
  const [creatingAcc, setCreatingAcc] = useState(false);

  // FX Exchange widget
  const [fxFromId, setFxFromId] = useState<number>(0);
  const [fxToId, setFxToId] = useState<number>(0);
  const [fxAmount, setFxAmount] = useState('5100000');
  const [exchanging, setExchanging] = useState(false);

  const isAdmin = user.role === 'ADMIN' || Boolean(user.permissions?.includes('config.manage'));

  const loadAll = useCallback(async () => {
    setLoading(true);
    try {
      const [fxR, fxT, accs, custs, feeList, limitList] = await Promise.all([
        api.getFxRates(),
        api.getFxTrades(),
        api.getAccounts(),
        api.getCustomers(),
        api.getFees(),
        api.getLimits(),
      ]);

      setRates(fxR);
      const rMap: Record<string, { buy_rate: string; sell_rate: string }> = {};
      fxR.forEach((r) => {
        rMap[r.code] = { buy_rate: String(r.buy_rate), sell_rate: String(r.sell_rate) };
      });
      setRateEdits(rMap);

      setTrades(fxT);
      setAccounts(accs);
      setCustomers(custs);

      if (custs.length > 0) {
        setNewAccCustId((prev) => (custs.some((c) => c.id === prev) ? prev : custs[0].id));
      }
      if (accs.length > 0) {
        setFxFromId((prev) => (accs.some((a) => a.id === prev) ? prev : accs[0].id));
        const second = accs.find((a) => (a.currency ?? 'VND') !== 'VND') ?? accs[1] ?? accs[0];
        setFxToId((prev) => (accs.some((a) => a.id === prev) ? prev : second.id));
      }

      setFees(feeList);
      const fMap: Record<
        string,
        { flat_fee: string; rate_bps: string; min_fee: string; max_fee: string }
      > = {};
      feeList.forEach((f) => {
        fMap[f.code] = {
          flat_fee: String(f.flat_fee),
          rate_bps: String(f.rate_bps),
          min_fee: String(f.min_fee),
          max_fee: String(f.max_fee),
        };
      });
      setFeeEdits(fMap);

      setLimits(limitList);
      const lMap: Record<number, { per_tx_limit: string; daily_limit: string }> = {};
      limitList.forEach((l) => {
        lMap[l.id] = {
          per_tx_limit: String(l.per_tx_limit),
          daily_limit: String(l.daily_limit),
        };
      });
      setLimitEdits(lMap);
    } catch (err) {
      notify('error', err instanceof Error ? err.message : 'Lỗi tải dữ liệu FX / Phí / Hạn mức');
    } finally {
      setLoading(false);
    }
  }, [notify]);

  useEffect(() => {
    void loadAll();
  }, [loadAll]);

  const handleSaveRate = async (code: string) => {
    const edit = rateEdits[code];
    if (!edit) return;
    setSavingKey(`rate-${code}`);
    try {
      await api.updateFxRate(code, {
        buy_rate: Number(edit.buy_rate),
        sell_rate: Number(edit.sell_rate),
      });
      notify('success', `Đã cập nhật tỷ giá ${code}.`);
      await loadAll();
    } catch (err) {
      notify('error', err instanceof Error ? err.message : 'Không thể cập nhật tỷ giá');
    } finally {
      setSavingKey(null);
    }
  };

  const handleCreateAccount = async (e: React.FormEvent) => {
    e.preventDefault();
    setCreatingAcc(true);
    try {
      const created = await api.createAccount({
        customer_id: Number(newAccCustId),
        currency: newAccCurrency,
        initial_deposit: Number(newAccDeposit || 0),
      });
      notify(
        'success',
        `Đã mở tài khoản ${created.account_number} (${created.currency ?? newAccCurrency}) cho ${created.customer_name}.`
      );
      setNewAccDeposit('0');
      await loadAll();
      setFxToId(created.id);
      onDataChanged();
    } catch (err) {
      notify('error', err instanceof Error ? err.message : 'Không thể mở tài khoản mới');
    } finally {
      setCreatingAcc(false);
    }
  };

  const handleExchangeFx = async (e: React.FormEvent) => {
    e.preventDefault();
    const amt = Number(fxAmount);
    if (!amt || amt <= 0) {
      notify('error', 'Số tiền quy đổi phải lớn hơn 0.');
      return;
    }
    setExchanging(true);
    try {
      const trade = await api.exchangeFx({
        from_account_id: Number(fxFromId),
        to_account_id: Number(fxToId),
        from_amount: amt,
      });
      notify(
        'success',
        `Quy đổi thành công: ${formatMoney(trade.from_amount, trade.from_currency)} → ${formatMoney(trade.to_amount, trade.to_currency)} (Tỷ giá: ${formatNumber(trade.rate_used)}).`
      );
      await loadAll();
      onDataChanged();
    } catch (err) {
      notify('error', err instanceof Error ? err.message : 'Quy đổi ngoại tệ thất bại');
    } finally {
      setExchanging(false);
    }
  };

  const handleSaveFee = async (code: string) => {
    const edit = feeEdits[code];
    if (!edit) return;
    setSavingKey(`fee-${code}`);
    try {
      await api.updateFee(code, {
        flat_fee: Number(edit.flat_fee),
        rate_bps: Number(edit.rate_bps),
        min_fee: Number(edit.min_fee),
        max_fee: Number(edit.max_fee),
      });
      notify('success', `Đã cập nhật biểu phí ${code}.`);
      await loadAll();
    } catch (err) {
      notify('error', err instanceof Error ? err.message : 'Không thể cập nhật biểu phí');
    } finally {
      setSavingKey(null);
    }
  };

  const handleTierChange = async (customerId: number, tier: CustomerTier) => {
    try {
      await api.updateCustomerTier(customerId, tier);
      notify('success', `Đã cập nhật hạng khách hàng thành ${tier}.`);
      await loadAll();
    } catch (err) {
      notify('error', err instanceof Error ? err.message : 'Không thể đổi hạng khách hàng');
    }
  };

  const handleSaveLimit = async (id: number) => {
    const edit = limitEdits[id];
    if (!edit) return;
    setSavingKey(`limit-${id}`);
    try {
      await api.updateLimit(id, {
        per_tx_limit: Number(edit.per_tx_limit),
        daily_limit: Number(edit.daily_limit),
      });
      notify('success', `Đã cập nhật hạn mức giao dịch #${id}.`);
      await loadAll();
    } catch (err) {
      notify('error', err instanceof Error ? err.message : 'Không thể cập nhật hạn mức');
    } finally {
      setSavingKey(null);
    }
  };

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 18 }}>
      <div className="flex-between">
        <div>
          <h2 style={{ margin: 0, fontSize: 20 }} className="flex-row">
            <Coins size={20} color="#0f766e" />
            Ngoại tệ, Biểu phí &amp; Hạn mức giao dịch
          </h2>
          <div className="text-sm text-muted">
            Quản lý tài khoản đa tiền tệ (VND/USD/EUR), quy đổi FX, biểu phí theo hạng khách hàng và hạn mức kênh giao dịch.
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

      {/* Section 1: FX Rates & Multi-Currency Account & FX Exchange */}
      <div
        style={{
          display: 'grid',
          gridTemplateColumns: 'repeat(auto-fit, minmax(340px, 1fr))',
          gap: 16,
        }}
      >
        {/* FX Rates Table */}
        <div className="card">
          <div className="card-header">
            <h3 className="card-title">Bảng tỷ giá ngoại tệ (so với VND)</h3>
          </div>
          <div className="table-wrap">
            <table>
              <thead>
                <tr>
                  <th>Mã</th>
                  <th>Tên ngoại tệ</th>
                  <th className="text-right">Mua vào</th>
                  <th className="text-right">Bán ra</th>
                  {isAdmin && <th className="text-right">Lưu</th>}
                </tr>
              </thead>
              <tbody>
                {rates.map((r) => {
                  const ed = rateEdits[r.code] ?? {
                    buy_rate: String(r.buy_rate),
                    sell_rate: String(r.sell_rate),
                  };
                  const disabled = !isAdmin || r.code === 'VND';
                  return (
                    <tr key={r.code}>
                      <td className="mono fw-700">{r.code}</td>
                      <td>{r.name}</td>
                      <td className="text-right">
                        {disabled ? (
                          <span className="num">{formatNumber(r.buy_rate)}</span>
                        ) : (
                          <input
                            className="input num text-right"
                            style={{ width: 105, padding: '4px 8px' }}
                            type="number"
                            value={ed.buy_rate}
                            onChange={(e) =>
                              setRateEdits((prev) => ({
                                ...prev,
                                [r.code]: { ...ed, buy_rate: e.target.value },
                              }))
                            }
                            aria-label={`Tỷ giá mua ${r.code}`}
                          />
                        )}
                      </td>
                      <td className="text-right">
                        {disabled ? (
                          <span className="num">{formatNumber(r.sell_rate)}</span>
                        ) : (
                          <input
                            className="input num text-right"
                            style={{ width: 105, padding: '4px 8px' }}
                            type="number"
                            value={ed.sell_rate}
                            onChange={(e) =>
                              setRateEdits((prev) => ({
                                ...prev,
                                [r.code]: { ...ed, sell_rate: e.target.value },
                              }))
                            }
                            aria-label={`Tỷ giá bán ${r.code}`}
                          />
                        )}
                      </td>
                      {isAdmin && (
                        <td className="text-right">
                          {r.code !== 'VND' && (
                            <button
                              type="button"
                              className="btn btn-secondary btn-sm"
                              disabled={savingKey === `rate-${r.code}`}
                              onClick={() => void handleSaveRate(r.code)}
                            >
                              <Save size={13} /> Lưu
                            </button>
                          )}
                        </td>
                      )}
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
        </div>

        {/* Open Multi-Currency Account */}
        <div className="card">
          <div className="card-header">
            <h3 className="card-title flex-row">
              <Plus size={17} color="#0f766e" />
              Mở tài khoản đa tiền tệ
            </h3>
          </div>
          <form onSubmit={handleCreateAccount}>
            <div className="field">
              <label htmlFor="fx-new-cust">Khách hàng</label>
              <select
                id="fx-new-cust"
                className="select"
                value={newAccCustId}
                onChange={(e) => setNewAccCustId(Number(e.target.value))}
              >
                {customers.map((c) => (
                  <option key={c.id} value={c.id}>
                    {c.customer_code} — {c.full_name} ({c.tier ?? 'STANDARD'})
                  </option>
                ))}
              </select>
            </div>
            <div className="form-grid">
              <div className="field">
                <label htmlFor="fx-new-cur">Loại tiền tệ</label>
                <select
                  id="fx-new-cur"
                  className="select"
                  value={newAccCurrency}
                  onChange={(e) => setNewAccCurrency(e.target.value as 'USD' | 'EUR' | 'VND')}
                >
                  <option value="USD">USD — Đô la Mỹ</option>
                  <option value="EUR">EUR — Euro</option>
                  <option value="VND">VND — Việt Nam Đồng</option>
                </select>
              </div>
              <div className="field">
                <label htmlFor="fx-new-dep">Số dư nạp ban đầu</label>
                <input
                  id="fx-new-dep"
                  className="input num"
                  type="number"
                  min={0}
                  value={newAccDeposit}
                  onChange={(e) => setNewAccDeposit(e.target.value)}
                />
              </div>
            </div>
            <button type="submit" className="btn btn-primary" disabled={creatingAcc || customers.length === 0}>
              <Plus size={15} /> {creatingAcc ? 'Đang mở...' : 'Mở tài khoản mới'}
            </button>
          </form>
        </div>
      </div>

      {/* FX Exchange Widget + History */}
      <div className="card">
        <div className="card-header">
          <h3 className="card-title flex-row">
            <ArrowLeftRight size={18} color="#1d4ed8" />
            Quy đổi Ngoại tệ (FX Exchange) &amp; Lịch sử giao dịch FX
          </h3>
        </div>

        <form onSubmit={handleExchangeFx} style={{ marginBottom: 16 }}>
          <div className="form-grid">
            <div className="field">
              <label htmlFor="fx-from-acc">Tài khoản nguồn</label>
              <select
                id="fx-from-acc"
                className="select"
                value={fxFromId}
                onChange={(e) => setFxFromId(Number(e.target.value))}
              >
                {accounts.map((a) => (
                  <option key={a.id} value={a.id}>
                    {a.account_number} [{a.currency ?? 'VND'}] — {a.customer_name} ({formatMoney(a.balance, a.currency)})
                  </option>
                ))}
              </select>
            </div>

            <div className="field">
              <label htmlFor="fx-to-acc">Tài khoản đích</label>
              <select
                id="fx-to-acc"
                className="select"
                value={fxToId}
                onChange={(e) => setFxToId(Number(e.target.value))}
              >
                {accounts.map((a) => (
                  <option key={a.id} value={a.id}>
                    {a.account_number} [{a.currency ?? 'VND'}] — {a.customer_name} ({formatMoney(a.balance, a.currency)})
                  </option>
                ))}
              </select>
            </div>

            <div className="field">
              <label htmlFor="fx-amt">Số tiền nguồn cần đổi</label>
              <input
                id="fx-amt"
                className="input num"
                type="number"
                min={1}
                value={fxAmount}
                onChange={(e) => setFxAmount(e.target.value)}
                required
              />
            </div>
          </div>

          <button type="submit" className="btn btn-accent" disabled={exchanging || accounts.length < 2}>
            <ArrowLeftRight size={15} /> {exchanging ? 'Đang quy đổi...' : 'Thực hiện quy đổi FX'}
          </button>
        </form>

        <div className="table-wrap">
          <table>
            <thead>
              <tr>
                <th>ID</th>
                <th>Cặp tiền tệ</th>
                <th className="text-right">Số tiền bán (Nguồn)</th>
                <th className="text-right">Số tiền nhận (Đích)</th>
                <th className="text-right">Tỷ giá áp dụng</th>
                <th className="text-right">Chênh lệch tỷ giá (VND)</th>
                <th>Thời gian</th>
              </tr>
            </thead>
            <tbody>
              {trades.map((t) => (
                <tr key={t.id}>
                  <td className="mono fw-700">#{t.id}</td>
                  <td>
                    <span className="badge badge-info mono">
                      {t.from_currency} → {t.to_currency}
                    </span>
                  </td>
                  <td className="text-right num fw-600">
                    {formatMoney(t.from_amount, t.from_currency)}
                  </td>
                  <td className="text-right num fw-700" style={{ color: '#0f766e' }}>
                    {formatMoney(t.to_amount, t.to_currency)}
                  </td>
                  <td className="text-right num">{formatNumber(t.rate_used)}</td>
                  <td className="text-right num">{formatVND(t.spread_vnd)}</td>
                  <td className="text-sm text-muted">{formatDateTime(t.created_at)}</td>
                </tr>
              ))}
              {!loading && trades.length === 0 && (
                <tr>
                  <td colSpan={7} className="text-muted" style={{ textAlign: 'center', padding: 18 }}>
                    Chưa có giao dịch quy đổi ngoại tệ nào.
                  </td>
                </tr>
              )}
            </tbody>
          </table>
        </div>
      </div>

      {/* Section 2: Fee Schedules & Customer Tiers */}
      <div className="card">
        <div className="card-header">
          <h3 className="card-title flex-row">
            <Shield size={18} color="#7c3aed" />
            Biểu phí dịch vụ &amp; Hạng khách hàng (VIP giảm 100%, GOLD giảm 50%)
          </h3>
        </div>

        <div className="table-wrap" style={{ marginBottom: 16 }}>
          <table>
            <thead>
              <tr>
                <th>Mã phí</th>
                <th>Tên loại phí</th>
                <th className="text-right">Phí cố định (VND)</th>
                <th className="text-right">Tỷ lệ (bps)</th>
                <th className="text-right">Tối thiểu</th>
                <th className="text-right">Tối đa</th>
                {isAdmin && <th className="text-right">Thao tác</th>}
              </tr>
            </thead>
            <tbody>
              {fees.map((f) => {
                const ed = feeEdits[f.code] ?? {
                  flat_fee: String(f.flat_fee),
                  rate_bps: String(f.rate_bps),
                  min_fee: String(f.min_fee),
                  max_fee: String(f.max_fee),
                };
                return (
                  <tr key={f.code}>
                    <td className="mono fw-700">{f.code}</td>
                    <td className="fw-600">{f.name}</td>
                    <td className="text-right">
                      {isAdmin ? (
                        <input
                          className="input num text-right"
                          style={{ width: 100, padding: '4px 8px' }}
                          type="number"
                          min={0}
                          value={ed.flat_fee}
                          onChange={(e) =>
                            setFeeEdits((prev) => ({
                              ...prev,
                              [f.code]: { ...ed, flat_fee: e.target.value },
                            }))
                          }
                          aria-label={`Phí cố định ${f.code}`}
                        />
                      ) : (
                        formatVND(f.flat_fee)
                      )}
                    </td>
                    <td className="text-right">
                      {isAdmin ? (
                        <input
                          className="input num text-right"
                          style={{ width: 85, padding: '4px 8px' }}
                          type="number"
                          min={0}
                          value={ed.rate_bps}
                          onChange={(e) =>
                            setFeeEdits((prev) => ({
                              ...prev,
                              [f.code]: { ...ed, rate_bps: e.target.value },
                            }))
                          }
                          aria-label={`Tỷ lệ bps ${f.code}`}
                        />
                      ) : (
                        `${f.rate_bps} bps`
                      )}
                    </td>
                    <td className="text-right">
                      {isAdmin ? (
                        <input
                          className="input num text-right"
                          style={{ width: 100, padding: '4px 8px' }}
                          type="number"
                          min={0}
                          value={ed.min_fee}
                          onChange={(e) =>
                            setFeeEdits((prev) => ({
                              ...prev,
                              [f.code]: { ...ed, min_fee: e.target.value },
                            }))
                          }
                          aria-label={`Phí tối thiểu ${f.code}`}
                        />
                      ) : (
                        formatVND(f.min_fee)
                      )}
                    </td>
                    <td className="text-right">
                      {isAdmin ? (
                        <input
                          className="input num text-right"
                          style={{ width: 110, padding: '4px 8px' }}
                          type="number"
                          min={0}
                          value={ed.max_fee}
                          onChange={(e) =>
                            setFeeEdits((prev) => ({
                              ...prev,
                              [f.code]: { ...ed, max_fee: e.target.value },
                            }))
                          }
                          aria-label={`Phí tối đa ${f.code}`}
                        />
                      ) : (
                        formatVND(f.max_fee)
                      )}
                    </td>
                    {isAdmin && (
                      <td className="text-right">
                        <button
                          type="button"
                          className="btn btn-primary btn-sm"
                          disabled={savingKey === `fee-${f.code}`}
                          onClick={() => void handleSaveFee(f.code)}
                        >
                          <Save size={13} /> Lưu phí
                        </button>
                      </td>
                    )}
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>

        <h4 style={{ margin: '0 0 10px', fontSize: 14 }}>Cập nhật nhanh hạng khách hàng</h4>
        <div className="table-wrap">
          <table>
            <thead>
              <tr>
                <th>Mã KH</th>
                <th>Họ và tên</th>
                <th>Hạng hiện tại</th>
                <th>Đổi hạng</th>
              </tr>
            </thead>
            <tbody>
              {customers.map((c) => {
                const tier = (c.tier ?? 'STANDARD') as CustomerTier;
                return (
                  <tr key={c.id}>
                    <td className="mono fw-600">{c.customer_code}</td>
                    <td className="fw-600">{c.full_name}</td>
                    <td>
                      <span className={tierBadgeClass(tier)}>{tier}</span>
                    </td>
                    <td>
                      <select
                        className="select"
                        style={{ width: 160, padding: '4px 8px', fontSize: 12.5 }}
                        value={tier}
                        onChange={(e) => void handleTierChange(c.id, e.target.value as CustomerTier)}
                      >
                        <option value="STANDARD">STANDARD (100% phí)</option>
                        <option value="GOLD">GOLD (Giảm 50% phí)</option>
                        <option value="VIP">VIP (Miễn 100% phí)</option>
                      </select>
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
      </div>

      {/* Section 3: Transaction Limits */}
      <div className="card">
        <div className="card-header">
          <h3 className="card-title flex-row">
            <SlidersHorizontal size={18} color="#1d4ed8" />
            Hạn mức giao dịch theo Hạng &amp; Kênh (IB / COUNTER)
          </h3>
        </div>

        <div className="table-wrap">
          <table>
            <thead>
              <tr>
                <th>Hạng khách hàng</th>
                <th>Kênh giao dịch</th>
                <th className="text-right">Hạn mức / 1 lần (VND)</th>
                <th className="text-right">Hạn mức / ngày (VND)</th>
                {isAdmin && <th className="text-right">Thao tác</th>}
              </tr>
            </thead>
            <tbody>
              {limits.map((lim) => {
                const ed = limitEdits[lim.id] ?? {
                  per_tx_limit: String(lim.per_tx_limit),
                  daily_limit: String(lim.daily_limit),
                };
                return (
                  <tr key={lim.id}>
                    <td>
                      <span className={tierBadgeClass(lim.tier)}>{lim.tier}</span>
                    </td>
                    <td>
                      <span className="badge badge-info mono">{lim.channel}</span>
                    </td>
                    <td className="text-right">
                      {isAdmin ? (
                        <input
                          className="input num text-right"
                          style={{ width: 165, padding: '4px 8px' }}
                          type="number"
                          min={0}
                          step={1000000}
                          value={ed.per_tx_limit}
                          onChange={(e) =>
                            setLimitEdits((prev) => ({
                              ...prev,
                              [lim.id]: { ...ed, per_tx_limit: e.target.value },
                            }))
                          }
                          aria-label={`Hạn mức mỗi lần ${lim.tier} ${lim.channel}`}
                        />
                      ) : (
                        formatVND(lim.per_tx_limit)
                      )}
                    </td>
                    <td className="text-right">
                      {isAdmin ? (
                        <input
                          className="input num text-right"
                          style={{ width: 165, padding: '4px 8px' }}
                          type="number"
                          min={0}
                          step={1000000}
                          value={ed.daily_limit}
                          onChange={(e) =>
                            setLimitEdits((prev) => ({
                              ...prev,
                              [lim.id]: { ...ed, daily_limit: e.target.value },
                            }))
                          }
                          aria-label={`Hạn mức ngày ${lim.tier} ${lim.channel}`}
                        />
                      ) : (
                        formatVND(lim.daily_limit)
                      )}
                    </td>
                    {isAdmin && (
                      <td className="text-right">
                        <button
                          type="button"
                          className="btn btn-primary btn-sm"
                          disabled={savingKey === `limit-${lim.id}`}
                          onClick={() => void handleSaveLimit(lim.id)}
                        >
                          <Save size={13} /> Lưu hạn mức
                        </button>
                      </td>
                    )}
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
      </div>
    </div>
  );
};
