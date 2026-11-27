import React, { useCallback, useEffect, useState } from 'react';
import {
  Activity,
  CheckCircle2,
  Cpu,
  Database,
  Flame,
  HardDrive,
  RefreshCw,
  ShieldCheck,
  Zap,
} from 'lucide-react';
import { api } from '../../api';
import type { EngineBenchmarkResult, EngineMetrics, User } from '../../types';
import { formatNumber, formatVND } from '../../utils/format';
import type { ToastKind } from '../Toast';

interface EngineMonitorTabProps {
  user: User;
  notify: (kind: ToastKind, msg: string) => void;
}

export const EngineMonitorTab: React.FC<EngineMonitorTabProps> = ({ user, notify }) => {
  const [metrics, setMetrics] = useState<EngineMetrics | null>(null);
  const [loading, setLoading] = useState(true);
  const [txCount, setTxCount] = useState<number>(1_000_000);
  const [runningBench, setRunningBench] = useState(false);
  const [benchResult, setBenchResult] = useState<EngineBenchmarkResult | null>(null);

  const loadMetrics = useCallback(async () => {
    setLoading(true);
    try {
      const data = await api.getEngineMetrics();
      setMetrics(data);
    } catch (err) {
      notify('error', err instanceof Error ? err.message : 'Lỗi tải thông số lõi engine');
    } finally {
      setLoading(false);
    }
  }, [notify]);

  useEffect(() => {
    void loadMetrics();
  }, [loadMetrics]);

  const canBenchmark =
    !user.permissions || user.permissions.includes('engine.benchmark');

  const handleRunBenchmark = async () => {
    setRunningBench(true);
    try {
      const res = await api.runEngineBenchmark(txCount);
      setBenchResult(res);
      notify(
        res.conserved && res.target_under_5ms ? 'success' : 'info',
        `Stress Test ${formatNumber(res.tx_count)} GD hoàn tất trong ${res.elapsed_ms.toFixed(2)} ms (${res.ms_per_1m_tx.toFixed(2)} ms / 1M GD).`
      );
      await loadMetrics();
    } catch (err) {
      notify('error', err instanceof Error ? err.message : 'Không thể chạy Stress Test');
    } finally {
      setRunningBench(false);
    }
  };

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 18 }}>
      <div className="flex-between">
        <div>
          <h2 style={{ margin: 0, fontSize: 20 }} className="flex-row">
            <Cpu size={20} color="#0f766e" />
            Giám sát Hiệu năng Lõi (Sharded RAM Ledger + Binary WAL)
          </h2>
          <div className="text-sm text-muted">
            Kiến trúc phân mảnh đa nhân không khóa chéo (Lock-Sharded RAM) kết hợp Group Commit Binary WAL 32-byte CRC32.
          </div>
        </div>
        <button
          type="button"
          className="btn btn-secondary btn-sm"
          onClick={() => void loadMetrics()}
          disabled={loading}
        >
          <RefreshCw size={14} /> {loading ? 'Đang tải...' : 'Làm mới metrics'}
        </button>
      </div>

      {metrics && (
        <>
          <div
            className={`alert ${metrics.ram_sqlite_consistent ? 'alert-success' : 'alert-warning'}`}
            style={{ justifyContent: 'space-between', alignItems: 'center', marginBottom: 0 }}
          >
            <div className="flex-row">
              <Database size={20} />
              <div>
                <strong>
                  Đối chiếu RAM Ledger vs SQLite:{' '}
                  {metrics.ram_sqlite_consistent ? 'ĐỒNG BỘ' : 'CHỜ ĐỒNG BỘ'}
                </strong>
                <div className="text-sm">
                  Tổng số dư RAM: <strong className="num">{formatVND(metrics.total_ram_balance)}</strong> •
                  Tổng số dư SQLite: <strong className="num">{formatVND(metrics.total_sqlite_balance)}</strong>
                </div>
              </div>
            </div>
            <span className={`badge ${metrics.ram_sqlite_consistent ? 'badge-success' : 'badge-warning'}`}>
              {metrics.ram_sqlite_consistent ? 'ĐỒNG BỘ' : 'CHỜ ĐỒNG BỘ'}
            </span>
          </div>

          <div className="kpi-grid" style={{ marginBottom: 0 }}>
            <div className="kpi-card">
              <div className="kpi-label">
                <span>Số Shards RAM</span>
                <Cpu size={16} color="#0f766e" />
              </div>
              <div className="kpi-value">{formatNumber(metrics.shards)} shards</div>
              <div className="kpi-sub">
                {formatNumber(metrics.accounts_in_ram)} tài khoản nạp sẵn trên RAM
              </div>
            </div>

            <div className="kpi-card">
              <div className="kpi-label">
                <span>Giao dịch qua RAM Engine</span>
                <Activity size={16} color="#1d4ed8" />
              </div>
              <div className="kpi-value">{formatNumber(metrics.total_tx_processed)}</div>
              <div className="kpi-sub">Tổng giao dịch xử lý không sai lệch</div>
            </div>

            <div className="kpi-card">
              <div className="kpi-label">
                <span>Binary WAL Group Commit</span>
                <HardDrive size={16} color="#7c3aed" />
              </div>
              <div className="kpi-value">{formatNumber(metrics.wal_records_written)} bản ghi</div>
              <div className="kpi-sub">
                Dung lượng: {formatNumber(metrics.wal_file_bytes)} bytes • Flush gần nhất:{' '}
                <strong className="num">{metrics.last_flush_ms.toFixed(2)} ms</strong>
              </div>
            </div>
          </div>

          <div className="card" style={{ padding: '12px 16px' }}>
            <div className="text-xs text-muted">
              Đường dẫn tệp Binary WAL: <code className="mono">{metrics.wal_path}</code>
            </div>
          </div>
        </>
      )}

      {/* Stress Test Card */}
      <div className="card">
        <div className="card-header">
          <div>
            <h3 className="card-title flex-row">
              <Flame size={18} color="#ea580c" />
              Kiểm thử Hiệu năng Lõi (In-Memory Double-Entry Benchmark)
            </h3>
            <div className="text-sm text-muted">
              Chạy trên các shard cô lập bằng đúng hot-path ShardedLedger (không ảnh hưởng số dư khách hàng thật).
            </div>
          </div>

          <div className="flex-row">
            <select
              className="select"
              style={{ width: 170 }}
              value={txCount}
              onChange={(e) => setTxCount(Number(e.target.value))}
              aria-label="Số lượng giao dịch benchmark"
            >
              <option value={1_000_000}>1.000.000 giao dịch</option>
              <option value={5_000_000}>5.000.000 giao dịch</option>
            </select>
            <button
              type="button"
              className="btn btn-primary"
              disabled={runningBench || !canBenchmark}
              onClick={() => void handleRunBenchmark()}
            >
              <Zap size={15} />
              {runningBench
                ? 'Đang chạy Stress Test...'
                : txCount === 1_000_000
                  ? 'Chạy Stress Test 1.000.000 GD'
                  : `Chạy Stress Test ${formatNumber(txCount)} GD`}
            </button>
          </div>
        </div>

        {!canBenchmark && (
          <div className="alert alert-warning">
            Tài khoản hiện tại không có quyền <code>engine.benchmark</code> để kích hoạt Stress Test.
          </div>
        )}

        {benchResult ? (
          <div style={{ display: 'flex', flexDirection: 'column', gap: 14 }}>
            <div
              className={`alert ${benchResult.target_under_5ms && benchResult.conserved ? 'alert-success' : 'alert-warning'}`}
              style={{ justifyContent: 'space-between', alignItems: 'center', marginBottom: 0 }}
            >
              <div className="flex-row">
                <CheckCircle2 size={20} />
                <div>
                  <strong>
                    Kết quả Stress Test {formatNumber(benchResult.tx_count)} giao dịch trên{' '}
                    {benchResult.shards} shards
                  </strong>
                  <div className="text-sm">
                    Thời gian thực thi: <strong className="num">{benchResult.elapsed_ms.toFixed(3)} ms</strong> •{' '}
                    Chuẩn quy đổi: <strong className="num">{benchResult.ms_per_1m_tx.toFixed(3)} ms / 1 triệu GD</strong>
                  </div>
                </div>
              </div>
              <div className="flex-row">
                <span className={`badge ${benchResult.target_under_5ms ? 'badge-success' : 'badge-warning'}`}>
                  {benchResult.target_under_5ms ? 'ĐẠT < 5 ms' : 'VƯỢT 5 ms'}
                </span>
                <span className={`badge ${benchResult.conserved ? 'badge-success' : 'badge-danger'}`}>
                  {benchResult.conserved ? '0 ₫ thất thoát' : 'SAI LỆCH TỔNG'}
                </span>
              </div>
            </div>

            <div className="kpi-grid" style={{ marginBottom: 0 }}>
              <div className="kpi-card">
                <div className="kpi-label">Tốc độ quy đổi / 1 triệu GD</div>
                <div className="kpi-value" style={{ color: '#0f766e' }}>
                  {benchResult.ms_per_1m_tx.toFixed(2)} ms / 1M GD
                </div>
                <div className="kpi-sub">Mục tiêu kiến trúc: &lt; 5,00 ms</div>
              </div>
              <div className="kpi-card">
                <div className="kpi-label">Thông lượng (TPS)</div>
                <div className="kpi-value" style={{ color: '#1d4ed8' }}>
                  {formatNumber(Math.round(benchResult.tps))} GD/giây
                </div>
                <div className="kpi-sub">Thực thi song song đa nhân CPU</div>
              </div>
              <div className="kpi-card">
                <div className="kpi-label">Bảo toàn tiền tệ (Double-Entry)</div>
                <div className="kpi-value flex-row" style={{ color: benchResult.conserved ? '#15803d' : '#b91c1c' }}>
                  <ShieldCheck size={20} />
                  <span>{benchResult.conserved ? '0 ₫ thất thoát' : 'Mất cân đối'}</span>
                </div>
                <div className="kpi-sub">Kiểm tra SUM(before) == SUM(after)</div>
              </div>
            </div>
          </div>
        ) : (
          <div className="text-muted text-sm">
            Nhấn <strong>Chạy Stress Test 1.000.000 GD</strong> để đo trực tiếp hiệu năng xử lý lệnh ghi nợ/ghi có trong bộ nhớ RAM.
          </div>
        )}
      </div>
    </div>
  );
};
