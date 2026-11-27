// Mặc định mọi hàm trong module là `private` (riêng tư).
// Phải thêm `pub` (public) thì file khác (như main.rs) mới gọi được!

const DIGITS: [&str; 10] = [
    "không", "một", "hai", "ba", "bốn", "năm", "sáu", "bảy", "tám", "chín",
];

/// Đọc nhóm 3 chữ số (000..999). `is_first_group` = true nếu là nhóm cao nhất bên trái.
fn read_triple(n: u64, is_first_group: bool) -> String {
    let tram = (n / 100) as usize;
    let chuc = ((n / 10) % 10) as usize;
    let don_vi = (n % 10) as usize;

    let mut parts: Vec<&str> = Vec::new();

    if !is_first_group || tram > 0 {
        parts.push(DIGITS[tram]);
        parts.push("trăm");
    }

    if chuc == 0 && don_vi > 0 && (!is_first_group || tram > 0) {
        parts.push("linh");
    } else if chuc == 1 {
        parts.push("mười");
    } else if chuc > 1 {
        parts.push(DIGITS[chuc]);
        parts.push("mươi");
    }

    if don_vi > 0 {
        if don_vi == 1 && chuc > 1 {
            parts.push("mốt");
        } else if don_vi == 5 && chuc >= 1 {
            parts.push("lăm");
        } else {
            parts.push(DIGITS[don_vi]);
        }
    }

    parts.join(" ")
}

/// Chuyển số tiền `i64` sang chữ tiếng Việt (ví dụ: 1_250_000 -> "một triệu hai trăm năm mươi nghìn đồng").
pub fn to_vietnamese_words(amount: i64) -> String {
    if amount == 0 {
        return String::from("không đồng");
    }

    let is_negative = amount < 0;
    let mut n = amount.unsigned_abs();

    let units = ["", "nghìn", "triệu", "tỷ", "nghìn tỷ", "triệu tỷ"];
    let mut groups: Vec<u64> = Vec::new();

    while n > 0 {
        groups.push(n % 1000);
        n /= 1000;
    }

    let mut result: Vec<String> = Vec::new();
    let total_groups = groups.len();

    for i in (0..total_groups).rev() {
        let g = groups[i];
        if g == 0 {
            continue;
        }
        let is_first = i == total_groups - 1;
        let text = read_triple(g, is_first);
        if units[i].is_empty() {
            result.push(text);
        } else {
            result.push(format!("{} {}", text, units[i]));
        }
    }

    let joined = result.join(" ");
    if is_negative {
        format!("âm {} đồng", joined)
    } else {
        format!("{} đồng", joined)
    }
}
