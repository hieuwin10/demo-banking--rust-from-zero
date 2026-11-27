use std::{
    fs::{File, OpenOptions},
    io::{BufReader, BufWriter, Read, Write},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use tokio::sync::{mpsc, oneshot};

/// Bảng tra cứu CRC-32 (chuẩn IEEE 802.3) sinh tại compile-time (`const fn`),
/// không cần thêm crate ngoài để kiểm tra toàn vẹn từng bản ghi WAL nhị phân.
const fn make_crc32_table() -> [u32; 256] {
    let mut table = [0u32; 256];
    let mut i = 0;
    while i < 256 {
        let mut crc = i as u32;
        let mut j = 0;
        while j < 8 {
            if crc & 1 != 0 {
                crc = (crc >> 1) ^ 0xEDB8_8320;
            } else {
                crc >>= 1;
            }
            j += 1;
        }
        table[i] = crc;
        i += 1;
    }
    table
}

const CRC32_TABLE: [u32; 256] = make_crc32_table();

pub fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFF_u32;
    for &b in bytes {
        let idx = ((crc ^ (b as u32)) & 0xFF) as usize;
        crc = (crc >> 8) ^ CRC32_TABLE[idx];
    }
    !crc
}

pub const OP_DEPOSIT: u8 = 1;
pub const OP_WITHDRAW: u8 = 2;
pub const OP_TRANSFER: u8 = 3;
pub const OP_SET_BALANCE: u8 = 4;

/// Bản ghi WAL nhị phân kích thước cố định 32 bytes (`#[repr(C)]`),
/// sắp xếp field theo căn chỉnh tự nhiên (8-byte -> 4-byte -> 1-byte) để không có padding ẩn.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WalRecord {
    pub tx_id: u64,
    pub amount: i64,
    pub from_id: u32,
    pub to_id: u32,
    pub crc32: u32,
    pub op_type: u8,
    pub _pad: [u8; 3],
}

const _: () = assert!(std::mem::size_of::<WalRecord>() == 32);

impl WalRecord {
    pub fn new(tx_id: u64, op_type: u8, from_id: u32, to_id: u32, amount: i64) -> Self {
        let mut rec = Self {
            tx_id,
            amount,
            from_id,
            to_id,
            crc32: 0,
            op_type,
            _pad: [0; 3],
        };
        let bytes = rec.to_bytes();
        rec.crc32 = crc32(&bytes[0..28]);
        rec
    }

    pub fn to_bytes(&self) -> [u8; 32] {
        let mut buf = [0u8; 32];
        buf[0..8].copy_from_slice(&self.tx_id.to_le_bytes());
        buf[8..16].copy_from_slice(&self.amount.to_le_bytes());
        buf[16..20].copy_from_slice(&self.from_id.to_le_bytes());
        buf[20..24].copy_from_slice(&self.to_id.to_le_bytes());
        buf[24] = self.op_type;
        buf[25..28].copy_from_slice(&self._pad);
        buf[28..32].copy_from_slice(&self.crc32.to_le_bytes());
        buf
    }

    pub fn from_bytes(buf: &[u8; 32]) -> Result<Self, &'static str> {
        let expected_crc = crc32(&buf[0..28]);
        let stored_crc = u32::from_le_bytes(buf[28..32].try_into().unwrap());
        if expected_crc != stored_crc {
            return Err("CRC32 mismatch");
        }

        Ok(Self {
            tx_id: u64::from_le_bytes(buf[0..8].try_into().unwrap()),
            amount: i64::from_le_bytes(buf[8..16].try_into().unwrap()),
            from_id: u32::from_le_bytes(buf[16..20].try_into().unwrap()),
            to_id: u32::from_le_bytes(buf[20..24].try_into().unwrap()),
            crc32: stored_crc,
            op_type: buf[24],
            _pad: [buf[25], buf[26], buf[27]],
        })
    }
}

#[derive(Debug)]
pub struct WalReplayResult {
    pub records: Vec<WalRecord>,
    pub stopped_on_corrupt: bool,
    pub valid_bytes: u64,
}

/// Đọc lại file `ledger.wal` tuần tự khi khởi động, xác thực CRC32 từng bản ghi 32-byte.
/// Nếu gặp phần đuôi bị cắt cụt (crash giữa chừng) hoặc sai CRC32, dừng an toàn tại bản ghi hợp lệ cuối cùng.
pub fn replay_wal(path: &Path) -> std::io::Result<WalReplayResult> {
    if !path.exists() {
        return Ok(WalReplayResult {
            records: Vec::new(),
            stopped_on_corrupt: false,
            valid_bytes: 0,
        });
    }

    let file = File::open(path)?;
    let mut reader = BufReader::new(file);
    let mut records = Vec::new();
    let mut buf = [0u8; 32];
    let mut valid_bytes: u64 = 0;
    let mut stopped_on_corrupt = false;

    loop {
        let mut read_len = 0;
        while read_len < 32 {
            let n = reader.read(&mut buf[read_len..])?;
            if n == 0 {
                break;
            }
            read_len += n;
        }

        if read_len == 0 {
            break;
        }
        if read_len < 32 {
            // Đuôi file bị cắt dở (< 32 bytes)
            stopped_on_corrupt = true;
            break;
        }

        match WalRecord::from_bytes(&buf) {
            Ok(rec) => {
                records.push(rec);
                valid_bytes += 32;
            }
            Err(_) => {
                stopped_on_corrupt = true;
                break;
            }
        }
    }

    Ok(WalReplayResult {
        records,
        stopped_on_corrupt,
        valid_bytes,
    })
}

enum WalMsg {
    Record(WalRecord),
    Flush(oneshot::Sender<()>),
}

#[derive(Clone)]
pub struct WalStats {
    pub records_written: Arc<AtomicU64>,
    pub file_bytes: Arc<AtomicU64>,
    pub last_flush_us: Arc<AtomicU64>,
}

/// Tác vụ nền Group Commit WAL: gom tối đa 4096 bản ghi hoặc chờ tối đa 5 ms rồi ghi đĩa một lần.
pub struct WalWriter {
    tx: mpsc::UnboundedSender<WalMsg>,
    pub stats: WalStats,
    pub path: PathBuf,
}

impl WalWriter {
    pub fn spawn(path: PathBuf) -> std::io::Result<Self> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }

        let initial_bytes = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        let initial_records = initial_bytes / 32;

        let stats = WalStats {
            records_written: Arc::new(AtomicU64::new(initial_records)),
            file_bytes: Arc::new(AtomicU64::new(initial_bytes)),
            last_flush_us: Arc::new(AtomicU64::new(0)),
        };

        let (tx, mut rx) = mpsc::unbounded_channel::<WalMsg>();
        let worker_stats = stats.clone();
        let worker_path = path.clone();

        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&worker_path)?;

        tokio::spawn(async move {
            let mut writer = BufWriter::with_capacity(128 * 1024, file);
            let mut batch: Vec<WalRecord> = Vec::with_capacity(4096);
            let mut waiters: Vec<oneshot::Sender<()>> = Vec::new();
            let mut ticker = tokio::time::interval(Duration::from_millis(5));
            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

            loop {
                tokio::select! {
                    maybe_msg = rx.recv() => {
                        match maybe_msg {
                            Some(WalMsg::Record(rec)) => {
                                batch.push(rec);
                                // Rút thêm các bản ghi đang sẵn trong channel (tối đa 4096)
                                while batch.len() < 4096 {
                                    match rx.try_recv() {
                                        Ok(WalMsg::Record(r)) => batch.push(r),
                                        Ok(WalMsg::Flush(done)) => waiters.push(done),
                                        Err(_) => break,
                                    }
                                }
                                if batch.len() >= 4096 || !waiters.is_empty() {
                                    flush_batch(&mut writer, &mut batch, &mut waiters, &worker_stats);
                                }
                            }
                            Some(WalMsg::Flush(done)) => {
                                waiters.push(done);
                                flush_batch(&mut writer, &mut batch, &mut waiters, &worker_stats);
                            }
                            None => {
                                flush_batch(&mut writer, &mut batch, &mut waiters, &worker_stats);
                                break;
                            }
                        }
                    }
                    _ = ticker.tick() => {
                        if !batch.is_empty() || !waiters.is_empty() {
                            flush_batch(&mut writer, &mut batch, &mut waiters, &worker_stats);
                        }
                    }
                }
            }
        });

        Ok(Self { tx, stats, path })
    }

    pub fn append(&self, record: WalRecord) {
        let _ = self.tx.send(WalMsg::Record(record));
    }

    pub async fn flush(&self) {
        let (done_tx, done_rx) = oneshot::channel();
        if self.tx.send(WalMsg::Flush(done_tx)).is_ok() {
            let _ = done_rx.await;
        }
    }
}

fn flush_batch(
    writer: &mut BufWriter<File>,
    batch: &mut Vec<WalRecord>,
    waiters: &mut Vec<oneshot::Sender<()>>,
    stats: &WalStats,
) {
    if !batch.is_empty() {
        let start = Instant::now();
        for rec in batch.iter() {
            let _ = writer.write_all(&rec.to_bytes());
        }
        let _ = writer.flush();
        let elapsed_us = start.elapsed().as_micros().max(1) as u64;
        let count = batch.len() as u64;
        batch.clear();

        stats.records_written.fetch_add(count, Ordering::Relaxed);
        stats.file_bytes.fetch_add(count * 32, Ordering::Relaxed);
        stats.last_flush_us.store(elapsed_us, Ordering::Relaxed);
    }

    for w in waiters.drain(..) {
        let _ = w.send(());
    }
}
