# Rust Core Banking System (Fineract-Inspired)

Hệ thống lõi ngân hàng (**Core Banking**) xây dựng bằng **Rust (`Axum` + `SQLx` + `SQLite`)** và **React 19 (`Vite 6` + `TypeScript`)**, kết hợp động cơ sổ cái sharded trên RAM đạt **`< 5 ms / 1 triệu giao dịch`** cùng 14 phân hệ nghiệp vụ ngân hàng thực tế.

---

## Kiến trúc nổi bật

- **Lõi hiệu năng cao (`< 5 ms / 1 triệu GD`):**
  - `ShardedLedger` chia shard theo số luồng CPU, khóa cặp shard theo thứ tự chống deadlock, mảng phẳng `Vec<i64>` (chính xác từng đồng VND, không dùng số thực).
  - **Binary WAL Group Commit:** Bản ghi nhị phân cố định 32 byte kèm mã kiểm tra **IEEE CRC32**, gom lô ghi đĩa bất đồng bộ và tự khôi phục khi khởi động lại.
- **Kế toán Sổ cái kép (Double-Entry General Ledger):** Mọi biến động tiền đều phát sinh bút toán cân đối `Tổng Nợ == Tổng Có`, kèm Bảng cân đối thử (*Trial Balance*), Bảng cân đối kế toán và Báo cáo KQKD.
- **Chuyển khoản ACID + Idempotency Key:** Bọc trong 1 SQLite Transaction và lưu kết quả theo khóa chống bấm đúp.
- **Quy trình 4 mắt (Maker–Checker) & RBAC chi tiết:** 18 quyền phân theo vai trò & ghi đè theo nhân viên, chặn tự duyệt lệnh của chính mình.
- **Audit Log chuỗi hash SHA-256:** Liên kết `prev_hash → entry_hash`, phát hiện ngay lập tức nếu dữ liệu bị sửa trộm.

---

## 14 Phân hệ & Chức năng chính

1. **Đa chi nhánh & Khách hàng (KYC):** Quản lý chi nhánh (`HN01`, `HCM01`), hồ sơ KYC (`PENDING` / `VERIFIED` / `FROZEN`).
2. **Tài khoản thanh toán & Chuyển khoản:** Nạp / Rút (kích hoạt Maker–Checker khi vượt ngưỡng), chuyển khoản nội bộ, tra cứu tên người nhận, sao kê đọc số tiền bằng chữ tiếng Việt.
3. **Tiết kiệm có kỳ hạn & Chốt ngày (EOD):** Mở/tất toán sổ 3/6/12 tháng, giả lập chốt ngày tự động tính lãi & hạch toán GL.
4. **Khoản vay & Lịch trả góp:** Phương thức `FLAT` / `DECLINING`, phê duyệt giải ngân, thu nợ, phạt quá hạn.
5. **Phân loại nợ nhóm 1–5 & Dự phòng rủi ro (NPL):** Tự động nhảy nhóm nợ và trích lập dự phòng khi chạy EOD.
6. **Đa tiền tệ & Tỷ giá (`VND / USD / EUR`):** Mở tài khoản ngoại tệ, mua bán quy đổi tỷ giá, hạch toán chênh lệch tỷ giá GL.
7. **Biểu phí & Hạng khách hàng (`STANDARD / GOLD / VIP`):** Miễn/giảm phí chuyển khoản theo hạng KH.
8. **Hạn mức giao dịch:** Kiểm soát hạn mức theo lần & theo ngày trên từng kênh (`IB`, `COUNTER`).
9. **Bảo mật nâng cao:** Đổi mật khẩu, xác thực OTP 2FA, tự khóa tài khoản 15 phút khi nhập sai mật khẩu 5 lần + Admin mở khóa.
10. **Thẻ ghi nợ & Tín dụng ảo (`DEBIT / CREDIT`):** Phát hành thẻ, khóa/mở thẻ, quẹt thẻ, hạn mức tín dụng & sao kê thẻ.
11. **Thấu chi (Overdraft):** Cấp hạn mức thấu chi cho phép chi âm trong giới hạn.
12. **Lệnh chi định kỳ, Hóa đơn & Chi lương CSV:** Chuyển khoản định kỳ trong EOD, thanh toán Điện/Nước/Internet, chi lương hàng loạt từ file CSV cho doanh nghiệp.
13. **Chống gian lận (AML):** Danh sách đen (`ACCOUNT_NUMBER`, `NATIONAL_ID`), tự bắt giao dịch lớn (`LARGE_TX`) và chia nhỏ giao dịch (`STRUCTURING`).
14. **Thông báo Realtime (WebSocket) & Báo cáo:** Chuông thông báo trực tiếp qua `/api/ws/notifications`, xuất **Sao kê CSV (UTF-8 BOM)** và **In PDF**.

---

## Khởi chạy nhanh (Localhost)

### 1. Backend (Rust — port `3001`)
```powershell
cd backend
cargo test
cargo run --release
```

### 2. Frontend (React + Vite — port `5173`)
```powershell
cd frontend
npm install
npm run dev -- --host 127.0.0.1 --port 5173
```

Mở trình duyệt tại: **http://127.0.0.1:5173**

### 3. Benchmark 1 tỷ giao dịch / ngày
```powershell
cd backend
cargo run --release --bin bench_1b
```

---

## Tài khoản Demo (Mật khẩu chung: `123456`)

| Cổng | Tài khoản | Vai trò / Mô tả |
| :--- | :--- | :--- |
| **Backoffice** | `admin` | Quản trị viên (Full quyền, cấu hình hệ thống) |
| **Backoffice** | `maker` | Giao dịch viên (Lập lệnh rút lớn / đề nghị giải ngân) |
| **Backoffice** | `checker` | Kiểm soát viên (Duyệt lệnh Maker–Checker, xác minh Audit/AML) |
| **Internet Banking** | `an.nguyen` | Khách hàng Nguyễn Văn An — TK `100001` (`50.000.000 ₫`) |
| **Internet Banking** | `binh.tran` | Khách hàng Trần Thị Bình — TK `100002` (`20.000.000 ₫`) |
