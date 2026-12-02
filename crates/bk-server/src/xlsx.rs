//! Pure-Rust, zero-unsafe, ZIP-bomb-resistant HUST TKB `.xlsx` parser.
//!
//! Reads OOXML ZIP archives using `flate2` (Raw Deflate) with a strict decompressed byte
//! cap, validates exact HUST timetable headers, normalizes shifts/weeks/rooms, and enforces
//! a single active term per file.

use std::collections::{BTreeSet, HashMap};
use std::io::Read as _;

use flate2::read::DeflateDecoder;
use thiserror::Error;

const MAX_ZIP_ENTRIES: usize = 512;
const MAX_XML_BYTES: usize = 64 * 1024 * 1024; // 64 MiB cap guards against ZIP bombs
const MAX_COLUMNS: usize = 128;

pub const REQUIRED_TIMETABLE_HEADERS: [&str; 13] = [
    "Kỳ",
    "Trường_Viện_Khoa",
    "Mã_lớp",
    "Mã_HP",
    "Tên_HP",
    "Thứ",
    "Thời_gian",
    "Kíp",
    "Tuần",
    "Phòng",
    "SLĐK",
    "SL_Max",
    "Trạng_thái",
];

#[derive(Debug, Error)]
pub enum XlsxError {
    #[error("Tệp tải lên không phải định dạng Excel .xlsx (ZIP) hợp lệ.")]
    InvalidZipFormat,
    #[error("Tệp .xlsx vượt quá giới hạn giải nén an toàn (chống ZIP bomb).")]
    DecompressedTooLarge,
    #[error("Tệp .xlsx thiếu trang tính dữ liệu (xl/worksheets/sheet1.xml).")]
    MissingWorksheet,
    #[error("Thiếu các cột bắt buộc của chuẩn TKB HUST: {0}")]
    MissingHeaders(String),
    #[error(
        "Tệp TKB chứa nhiều hơn một học kỳ ({0}). Hệ thống chỉ hỗ trợ đồng bộ 1 học kỳ duy nhất."
    )]
    MultipleTerms(String),
    #[error("Không tìm thấy dòng lịch học hoạt động nào trong tệp Excel.")]
    NoActiveRows,
    #[error("Lỗi đọc dữ liệu XML trong tệp .xlsx: {0}")]
    MalformedXml(String),
}

#[derive(Debug, Clone)]
pub struct ParsedTimetableRow {
    pub term_code: String,
    pub class_code: String,
    pub parent_class_code: Option<String>,
    pub course_code: String,
    pub course_name: String,
    pub class_type: String,
    pub unit_code: Option<String>,
    pub room_code: String,
    pub building_code: String,
    pub day_of_week: i16,
    pub shift: String,
    pub start_min: i16,
    pub end_min: i16,
    pub time_text: String,
    pub weeks: Vec<i16>,
    pub weeks_raw: Option<String>,
    pub sl_dk: i32,
    pub sl_max: i32,
    pub status: String,
}

#[derive(Debug, Clone)]
pub struct ParsedTimetableWorkbook {
    pub term_code: String,
    pub rows: Vec<ParsedTimetableRow>,
    pub skipped_rows: usize,
}

struct ZipEntryMeta {
    comp_method: u16,
    comp_size: usize,
    local_header_offset: usize,
}

fn read_u16_le(buf: &[u8], off: usize) -> Option<u16> {
    let slice = buf.get(off..off.checked_add(2)?)?;
    Some(u16::from_le_bytes([slice[0], slice[1]]))
}

fn read_u32_le(buf: &[u8], off: usize) -> Option<u32> {
    let slice = buf.get(off..off.checked_add(4)?)?;
    Some(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn parse_zip_directory(data: &[u8]) -> Result<HashMap<String, ZipEntryMeta>, XlsxError> {
    if data.len() < 22 || !data.starts_with(b"PK") {
        return Err(XlsxError::InvalidZipFormat);
    }

    let min_eocd = data.len().saturating_sub(65_557);
    let mut eocd_pos: Option<usize> = None;
    let mut pos = data.len() - 22;
    loop {
        if data.get(pos..pos + 4) == Some(b"PK\x05\x06") {
            let comment_len = usize::from(read_u16_le(data, pos + 20).unwrap_or(u16::MAX));
            if pos + 22 + comment_len == data.len() {
                eocd_pos = Some(pos);
                break;
            }
        }
        if pos == min_eocd {
            break;
        }
        pos -= 1;
    }

    let eocd = eocd_pos.ok_or(XlsxError::InvalidZipFormat)?;
    let entry_count = usize::from(read_u16_le(data, eocd + 10).ok_or(XlsxError::InvalidZipFormat)?);
    if entry_count > MAX_ZIP_ENTRIES {
        return Err(XlsxError::DecompressedTooLarge);
    }
    let cd_size = read_u32_le(data, eocd + 12).ok_or(XlsxError::InvalidZipFormat)? as usize;
    let cd_offset = read_u32_le(data, eocd + 16).ok_or(XlsxError::InvalidZipFormat)? as usize;
    let cd_end = cd_offset
        .checked_add(cd_size)
        .filter(|&end| end <= data.len())
        .ok_or(XlsxError::InvalidZipFormat)?;

    let mut entries = HashMap::with_capacity(entry_count.min(64));
    let mut cur = cd_offset;
    for _ in 0..entry_count {
        if cur + 46 > cd_end || data.get(cur..cur + 4) != Some(b"PK\x01\x02") {
            return Err(XlsxError::InvalidZipFormat);
        }
        let comp_method = read_u16_le(data, cur + 10).ok_or(XlsxError::InvalidZipFormat)?;
        let comp_size = read_u32_le(data, cur + 20).ok_or(XlsxError::InvalidZipFormat)? as usize;
        let name_len = usize::from(read_u16_le(data, cur + 28).ok_or(XlsxError::InvalidZipFormat)?);
        let extra_len =
            usize::from(read_u16_le(data, cur + 30).ok_or(XlsxError::InvalidZipFormat)?);
        let comment_len =
            usize::from(read_u16_le(data, cur + 32).ok_or(XlsxError::InvalidZipFormat)?);
        let local_header_offset =
            read_u32_le(data, cur + 42).ok_or(XlsxError::InvalidZipFormat)? as usize;

        let name_start = cur + 46;
        let name_end = name_start
            .checked_add(name_len)
            .filter(|&e| e <= cd_end)
            .ok_or(XlsxError::InvalidZipFormat)?;
        let raw_name = std::str::from_utf8(&data[name_start..name_end])
            .map_err(|_| XlsxError::InvalidZipFormat)?;
        let norm_name = raw_name
            .replace('\\', "/")
            .trim_start_matches('/')
            .to_owned();

        entries.insert(
            norm_name,
            ZipEntryMeta {
                comp_method,
                comp_size,
                local_header_offset,
            },
        );

        cur = name_end
            .checked_add(extra_len)
            .and_then(|v| v.checked_add(comment_len))
            .ok_or(XlsxError::InvalidZipFormat)?;
    }

    Ok(entries)
}

fn extract_zip_entry(data: &[u8], meta: &ZipEntryMeta) -> Result<String, XlsxError> {
    let off = meta.local_header_offset;
    if off.checked_add(30).is_none_or(|e| e > data.len())
        || data.get(off..off + 4) != Some(b"PK\x03\x04")
    {
        return Err(XlsxError::InvalidZipFormat);
    }
    let lfh_name_len = usize::from(read_u16_le(data, off + 26).ok_or(XlsxError::InvalidZipFormat)?);
    let lfh_extra_len =
        usize::from(read_u16_le(data, off + 28).ok_or(XlsxError::InvalidZipFormat)?);
    let payload_start = off
        .checked_add(30)
        .and_then(|v| v.checked_add(lfh_name_len))
        .and_then(|v| v.checked_add(lfh_extra_len))
        .ok_or(XlsxError::InvalidZipFormat)?;
    let payload_end = payload_start
        .checked_add(meta.comp_size)
        .filter(|&e| e <= data.len())
        .ok_or(XlsxError::InvalidZipFormat)?;
    let payload = &data[payload_start..payload_end];

    let bytes = match meta.comp_method {
        0 => {
            if payload.len() > MAX_XML_BYTES {
                return Err(XlsxError::DecompressedTooLarge);
            }
            payload.to_vec()
        }
        8 => {
            let mut decoder = DeflateDecoder::new(payload).take((MAX_XML_BYTES + 1) as u64);
            let mut out = Vec::new();
            decoder
                .read_to_end(&mut out)
                .map_err(|_| XlsxError::InvalidZipFormat)?;
            if out.len() > MAX_XML_BYTES {
                return Err(XlsxError::DecompressedTooLarge);
            }
            out
        }
        _ => return Err(XlsxError::InvalidZipFormat),
    };

    String::from_utf8(bytes).map_err(|e| XlsxError::MalformedXml(e.to_string()))
}

fn unescape_xml(raw: &str) -> String {
    if !raw.contains('&') {
        return raw.to_owned();
    }
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.char_indices().peekable();
    while let Some((idx, ch)) = chars.next() {
        if ch == '&'
            && let Some(semi_rel) = raw[idx + 1..].find(';')
        {
            let entity = &raw[idx + 1..idx + 1 + semi_rel];
            let decoded = match entity {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                    u32::from_str_radix(&entity[2..], 16)
                        .ok()
                        .and_then(char::from_u32)
                }
                _ if entity.starts_with('#') => {
                    entity[1..].parse::<u32>().ok().and_then(char::from_u32)
                }
                _ => None,
            };
            if let Some(c) = decoded {
                out.push(c);
                let end_idx = idx + 1 + semi_rel;
                while let Some(&(next_i, _)) = chars.peek() {
                    if next_i <= end_idx {
                        chars.next();
                    } else {
                        break;
                    }
                }
                continue;
            }
        }
        out.push(ch);
    }
    out
}

fn tag_local_name(tag_inner: &str) -> &str {
    let trimmed = tag_inner.trim_start_matches('/').trim_end_matches('/');
    let end = trimmed
        .find(|c: char| c.is_ascii_whitespace() || c == '/')
        .unwrap_or(trimmed.len());
    let name = &trimmed[..end];
    name.rsplit(':').next().unwrap_or(name)
}

fn find_attr<'a>(tag_inner: &'a str, attr: &str) -> Option<&'a str> {
    let bytes = tag_inner.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_whitespace() {
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            let name_start = i;
            while i < bytes.len() && bytes[i] != b'=' && !bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            let raw_name = &tag_inner[name_start..i];
            let local = raw_name.rsplit(':').next().unwrap_or(raw_name);
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i < bytes.len() && bytes[i] == b'=' {
                i += 1;
                while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                    i += 1;
                }
                if i < bytes.len() && (bytes[i] == b'"' || bytes[i] == b'\'') {
                    let quote = bytes[i];
                    i += 1;
                    let val_start = i;
                    while i < bytes.len() && bytes[i] != quote {
                        i += 1;
                    }
                    let val = &tag_inner[val_start..i];
                    if i < bytes.len() {
                        i += 1;
                    }
                    if local == attr {
                        return Some(val);
                    }
                    continue;
                }
            }
        } else {
            i += 1;
        }
    }
    None
}

fn parse_col_index(cell_ref: &str) -> Option<usize> {
    let mut col: usize = 0;
    let mut saw_alpha = false;
    for ch in cell_ref.bytes() {
        if ch.is_ascii_alphabetic() {
            saw_alpha = true;
            let digit = usize::from(ch.to_ascii_uppercase() - b'A') + 1;
            col = col.checked_mul(26)?.checked_add(digit)?;
        } else {
            break;
        }
    }
    if saw_alpha && col > 0 {
        Some(col - 1)
    } else {
        None
    }
}

fn parse_shared_strings(xml: &str) -> Vec<String> {
    let mut sst = Vec::new();
    let bytes = xml.as_bytes();
    let mut i = 0;
    let mut in_si = false;
    let mut in_t = false;
    let mut cur_si = String::new();
    let mut text_start = 0;

    while i < bytes.len() {
        if bytes[i] == b'<' {
            if in_t {
                cur_si.push_str(&unescape_xml(&xml[text_start..i]));
                in_t = false;
            }
            let Some(rel_end) = xml[i + 1..].find('>') else {
                break;
            };
            let tag_end = i + 1 + rel_end;
            let inner = &xml[i + 1..tag_end];
            if !inner.starts_with('?') && !inner.starts_with('!') {
                let is_closing = inner.starts_with('/');
                let is_self_closing = inner.ends_with('/');
                let local = tag_local_name(inner);
                if local == "si" {
                    if is_closing {
                        if in_si {
                            sst.push(std::mem::take(&mut cur_si));
                            in_si = false;
                        }
                    } else if is_self_closing {
                        sst.push(String::new());
                    } else {
                        cur_si.clear();
                        in_si = true;
                    }
                } else if in_si && local == "t" && !is_closing && !is_self_closing {
                    in_t = true;
                    text_start = tag_end + 1;
                }
            }
            i = tag_end + 1;
        } else {
            i += 1;
        }
    }

    sst
}

fn resolve_first_sheet_path(
    data: &[u8],
    entries: &HashMap<String, ZipEntryMeta>,
) -> Option<String> {
    let wb_xml = entries
        .get("xl/workbook.xml")
        .and_then(|m| extract_zip_entry(data, m).ok())?;
    let mut first_rid: Option<String> = None;
    let mut cur = 0;
    while let Some(lt) = wb_xml[cur..].find('<') {
        let start = cur + lt + 1;
        let Some(gt) = wb_xml[start..].find('>') else {
            break;
        };
        let inner = &wb_xml[start..start + gt];
        if !inner.starts_with('/')
            && !inner.starts_with('?')
            && tag_local_name(inner) == "sheet"
            && let Some(rid) = find_attr(inner, "id")
        {
            first_rid = Some(rid.to_owned());
            break;
        }
        cur = start + gt + 1;
    }

    let rid = first_rid?;
    let rels_xml = entries
        .get("xl/_rels/workbook.xml.rels")
        .and_then(|m| extract_zip_entry(data, m).ok())?;

    let mut cur = 0;
    while let Some(lt) = rels_xml[cur..].find('<') {
        let start = cur + lt + 1;
        let Some(gt) = rels_xml[start..].find('>') else {
            break;
        };
        let inner = &rels_xml[start..start + gt];
        if !inner.starts_with('/')
            && tag_local_name(inner) == "Relationship"
            && find_attr(inner, "Id") == Some(rid.as_str())
            && let Some(target) = find_attr(inner, "Target")
        {
            let clean = target.trim_start_matches('/');
            return if clean.starts_with("xl/") {
                Some(clean.to_owned())
            } else {
                Some(format!("xl/{clean}"))
            };
        }
        cur = start + gt + 1;
    }

    None
}

fn parse_worksheet_rows(xml: &str, sst: &[String]) -> Vec<Vec<String>> {
    let mut rows: Vec<Vec<String>> = Vec::new();
    let bytes = xml.as_bytes();
    let mut i = 0;

    let mut in_row = false;
    let mut cur_row: Vec<String> = Vec::new();
    let mut next_col: usize = 0;

    let mut in_cell = false;
    let mut cell_col: usize = 0;
    let mut cell_is_shared = false;
    let mut cell_is_inline = false;
    let mut cell_val = String::new();

    let mut in_v = false;
    let mut in_t = false;
    let mut text_start = 0;

    while i < bytes.len() {
        if bytes[i] == b'<' {
            if in_v {
                cell_val.push_str(&unescape_xml(&xml[text_start..i]));
                in_v = false;
            } else if in_t {
                cell_val.push_str(&unescape_xml(&xml[text_start..i]));
                in_t = false;
            }
            let Some(rel_end) = xml[i + 1..].find('>') else {
                break;
            };
            let tag_end = i + 1 + rel_end;
            let inner = &xml[i + 1..tag_end];
            if !inner.starts_with('?') && !inner.starts_with('!') {
                let is_closing = inner.starts_with('/');
                let is_self_closing = inner.ends_with('/');
                let local = tag_local_name(inner);
                match local {
                    "row" => {
                        if is_closing {
                            if in_row {
                                rows.push(std::mem::take(&mut cur_row));
                                in_row = false;
                            }
                        } else if !is_self_closing {
                            cur_row.clear();
                            next_col = 0;
                            in_row = true;
                        }
                    }
                    "c" if in_row => {
                        if is_closing {
                            if in_cell && cell_col < MAX_COLUMNS {
                                let resolved = if cell_is_shared {
                                    cell_val
                                        .trim()
                                        .parse::<usize>()
                                        .ok()
                                        .and_then(|idx| sst.get(idx))
                                        .cloned()
                                        .unwrap_or_default()
                                } else {
                                    std::mem::take(&mut cell_val)
                                };
                                if cur_row.len() <= cell_col {
                                    cur_row.resize(cell_col + 1, String::new());
                                }
                                cur_row[cell_col] = resolved;
                            }
                            in_cell = false;
                            cell_val.clear();
                        } else {
                            let col = find_attr(inner, "r")
                                .and_then(parse_col_index)
                                .unwrap_or(next_col);
                            next_col = col.saturating_add(1);
                            if !is_self_closing {
                                let t_attr = find_attr(inner, "t").unwrap_or("");
                                cell_col = col;
                                cell_is_shared = t_attr == "s";
                                cell_is_inline = t_attr == "inlineStr";
                                cell_val.clear();
                                in_cell = true;
                            }
                        }
                    }
                    "v" if in_cell && !cell_is_inline && !is_closing && !is_self_closing => {
                        in_v = true;
                        text_start = tag_end + 1;
                    }
                    "t" if in_cell && cell_is_inline && !is_closing && !is_self_closing => {
                        in_t = true;
                        text_start = tag_end + 1;
                    }
                    _ => {}
                }
            }
            i = tag_end + 1;
        } else {
            i += 1;
        }
    }

    rows
}

fn clean_ws(raw: &str) -> String {
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn map_timetable_unit(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("NULL") {
        return None;
    }
    let mapped = match trimmed {
        "TCK" => "SME",
        "TDDT" => "SEEE",
        "THKHSS" => "SCLS",
        "TVL" => "SMSE",
        "KKTVQL" => "SEM",
        "TCNTT" => "SoICT",
        "KTTD" => "FAMI",
        "VVLKT" => "SEP",
        "KNN" => "SOFL",
        "KML" => "FPT",
        "KSPKT" => "FED",
        "BGDTC" => "GDTC",
        "KGDQP" => "GDQP",
        "TTNNHT" => "TTNNHT",
        other => other,
    };
    Some(mapped.to_owned())
}

fn infer_building_code(room_code: &str) -> String {
    if room_code.eq_ignore_ascii_case("Online") {
        return "ONLINE".to_owned();
    }
    if room_code.eq_ignore_ascii_case("TBD") {
        return "TBD".to_owned();
    }
    if room_code.starts_with("D3-5") {
        return "D3-5".to_owned();
    }
    if room_code.starts_with("15B-TQBuu") {
        return "15B-TQBuu".to_owned();
    }
    let prefix = room_code.split('-').next().unwrap_or(room_code).trim();
    match prefix {
        "TVTQB" => "TQB".to_owned(),
        "GĐ" if room_code.starts_with("GĐ-B1") => "B1".to_owned(),
        "NhaT" => "T".to_owned(),
        "Bể bơi" => "POOL".to_owned(),
        other => other.to_owned(),
    }
}

fn parse_timetable_time(raw: &str) -> (i16, i16, String) {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("NULL") {
        return (480, 570, "Chưa xếp lịch".to_owned());
    }
    let norm = trimmed.replace(['–', '—', ' '], "-");
    let parts: Vec<&str> = norm.split('-').filter(|p| !p.is_empty()).collect();
    if parts.len() != 2 {
        return (480, 570, trimmed.to_owned());
    }
    let parse_one = |s: &str| -> Option<i16> {
        let digits: String = s.chars().filter(|c| c.is_ascii_digit()).collect();
        let padded = match digits.len() {
            3 => format!("0{digits}"),
            4 => digits,
            _ => return None,
        };
        let hh: i16 = padded[0..2].parse().ok()?;
        let mm: i16 = padded[2..4].parse().ok()?;
        if !(0..=24).contains(&hh) || !(0..=59).contains(&mm) || (hh == 24 && mm > 0) {
            return None;
        }
        Some(hh * 60 + mm)
    };
    let (Some(smin), Some(mut emin)) = (parse_one(parts[0]), parse_one(parts[1])) else {
        return (480, 570, trimmed.to_owned());
    };
    if emin < smin {
        emin = (smin + 90).min(1440);
    } else if emin == smin {
        emin = (smin + 45).min(1440);
    }
    let smin = smin.clamp(0, 1438);
    let emin = emin.clamp(smin + 1, 1440);
    let fmt = format!(
        "{:02}:{:02}-{:02}:{:02}",
        smin / 60,
        smin % 60,
        emin / 60,
        emin % 60
    );
    (smin, emin, fmt)
}

fn parse_timetable_weeks(raw: &str) -> Vec<i16> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("NULL") {
        return Vec::new();
    }
    // Fix dot-typo alternating weeks (e.g. "11.13" -> [11, 13]) matching HUST ETL rules
    let normalized = trimmed.replace('.', ",");
    let mut set = BTreeSet::new();
    for part in normalized.split([',', ';']) {
        let tok = part.trim();
        if tok.is_empty() {
            continue;
        }
        if let Some((a, b)) = tok.split_once('-') {
            if let (Ok(x), Ok(y)) = (a.trim().parse::<i16>(), b.trim().parse::<i16>()) {
                let (lo, hi) = if x <= y { (x, y) } else { (y, x) };
                for w in lo.max(1)..=hi.min(53) {
                    set.insert(w);
                }
            }
        } else if let Ok(w) = tok.parse::<i16>()
            && (1..=53).contains(&w)
        {
            set.insert(w);
        }
    }
    set.into_iter().collect()
}

fn parse_nonneg_int(raw: &str) -> i32 {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("NULL") {
        return 0;
    }
    if let Ok(v) = trimmed.parse::<i32>() {
        return v.max(0);
    }
    if let Ok(f) = trimmed.parse::<f64>()
        && f.is_finite()
        && f >= 0.0
    {
        return (f.round() as i64).clamp(0, i64::from(i32::MAX)) as i32;
    }
    0
}

fn is_cancelled_status(status: &str) -> bool {
    let low = status.trim().to_lowercase();
    low == "huỷ lớp" || low == "hủy lớp"
}

/// Parses and validates a HUST timetable `.xlsx` workbook from raw bytes.
pub fn parse_timetable_xlsx(data: &[u8]) -> Result<ParsedTimetableWorkbook, XlsxError> {
    let entries = parse_zip_directory(data)?;
    let sst = match entries.get("xl/sharedStrings.xml") {
        Some(meta) => {
            let xml = extract_zip_entry(data, meta)?;
            parse_shared_strings(&xml)
        }
        None => Vec::new(),
    };

    let sheet_path = resolve_first_sheet_path(data, &entries)
        .filter(|p| entries.contains_key(p))
        .unwrap_or_else(|| "xl/worksheets/sheet1.xml".to_owned());
    let sheet_meta = entries
        .get(&sheet_path)
        .ok_or(XlsxError::MissingWorksheet)?;
    let sheet_xml = extract_zip_entry(data, sheet_meta)?;
    let all_rows = parse_worksheet_rows(&sheet_xml, &sst);

    // Find HUST header row within first 15 rows
    let mut header_idx: Option<usize> = None;
    let mut col_map: HashMap<String, usize> = HashMap::new();
    let mut best_missing: Vec<&str> = REQUIRED_TIMETABLE_HEADERS.to_vec();

    for (r_idx, row) in all_rows.iter().take(15).enumerate() {
        let mut map = HashMap::new();
        for (c_idx, val) in row.iter().enumerate() {
            let key = val.trim();
            if !key.is_empty() {
                map.insert(key.to_owned(), c_idx);
            }
        }
        let missing: Vec<&str> = REQUIRED_TIMETABLE_HEADERS
            .iter()
            .copied()
            .filter(|req| !map.contains_key(*req))
            .collect();
        if missing.is_empty() {
            header_idx = Some(r_idx);
            col_map = map;
            break;
        }
        if missing.len() < best_missing.len() {
            best_missing = missing;
        }
    }

    let hdr_row = header_idx.ok_or_else(|| XlsxError::MissingHeaders(best_missing.join(", ")))?;

    fn row_cell<'a>(row: &'a [String], col_map: &HashMap<String, usize>, name: &str) -> &'a str {
        col_map
            .get(name)
            .and_then(|&idx| row.get(idx))
            .map(String::as_str)
            .unwrap_or("")
    }

    let mut active_rows = Vec::with_capacity(all_rows.len().saturating_sub(hdr_row + 1));
    let mut skipped_rows = 0_usize;
    let mut distinct_terms = BTreeSet::new();

    for row in all_rows.iter().skip(hdr_row + 1) {
        if row.iter().all(|v| v.trim().is_empty()) {
            continue;
        }
        let status = clean_ws(row_cell(row, &col_map, "Trạng_thái"));
        if is_cancelled_status(&status) {
            skipped_rows += 1;
            continue;
        }

        let term_raw = clean_ws(row_cell(row, &col_map, "Kỳ"));
        let class_code = clean_ws(row_cell(row, &col_map, "Mã_lớp"));
        let course_code = clean_ws(row_cell(row, &col_map, "Mã_HP"));
        let course_name = clean_ws(row_cell(row, &col_map, "Tên_HP"));
        if class_code.is_empty() || course_code.is_empty() {
            skipped_rows += 1;
            continue;
        }
        if !term_raw.is_empty() && !term_raw.eq_ignore_ascii_case("NULL") {
            distinct_terms.insert(term_raw.clone());
        }

        let parent_raw = clean_ws(row_cell(row, &col_map, "Mã_lớp_kèm"));
        let parent_class_code = if parent_raw.is_empty() || parent_raw.eq_ignore_ascii_case("NULL")
        {
            None
        } else {
            Some(parent_raw)
        };
        let class_type = {
            let ct = clean_ws(row_cell(row, &col_map, "Loại_lớp"));
            if ct.is_empty() || ct.eq_ignore_ascii_case("NULL") {
                "LT".to_owned()
            } else {
                ct
            }
        };

        let unit_code = map_timetable_unit(row_cell(row, &col_map, "Trường_Viện_Khoa"));
        let day_of_week_raw = clean_ws(row_cell(row, &col_map, "Thứ"));
        let is_scheduled =
            !day_of_week_raw.is_empty() && !day_of_week_raw.eq_ignore_ascii_case("NULL");
        let day_of_week = if is_scheduled {
            let parsed = parse_nonneg_int(&day_of_week_raw);
            i16::try_from(parsed).unwrap_or(7).clamp(2, 8)
        } else {
            7
        };

        let (start_min, end_min, time_text) =
            parse_timetable_time(row_cell(row, &col_map, "Thời_gian"));
        let raw_shift = clean_ws(row_cell(row, &col_map, "Kíp"));
        let shift = if !is_scheduled {
            "Sáng".to_owned()
        } else if start_min >= 1050 {
            "Tối".to_owned()
        } else if matches!(raw_shift.as_str(), "Sáng" | "Chiều" | "Tối") {
            raw_shift
        } else if start_min < 735 {
            "Sáng".to_owned()
        } else {
            "Chiều".to_owned()
        };

        let weeks_cell = row_cell(row, &col_map, "Tuần").trim();
        let weeks_raw = if weeks_cell.is_empty() || weeks_cell.eq_ignore_ascii_case("NULL") {
            None
        } else {
            Some(weeks_cell.to_owned())
        };
        let weeks = parse_timetable_weeks(weeks_cell);

        let room_trimmed = row_cell(row, &col_map, "Phòng").trim();
        let room_code = if room_trimmed.is_empty() || room_trimmed.eq_ignore_ascii_case("NULL") {
            "TBD".to_owned()
        } else {
            room_trimmed.to_owned()
        };
        let building_code = infer_building_code(&room_code);

        let sl_dk = parse_nonneg_int(row_cell(row, &col_map, "SLĐK"));
        let sl_max = parse_nonneg_int(row_cell(row, &col_map, "SL_Max"));

        let resolved_course_name = if course_name.is_empty() {
            course_code.clone()
        } else {
            course_name
        };

        active_rows.push(ParsedTimetableRow {
            term_code: term_raw,
            class_code,
            parent_class_code,
            course_code,
            course_name: resolved_course_name,
            class_type,
            unit_code,
            room_code,
            building_code,
            day_of_week,
            shift,
            start_min,
            end_min,
            time_text,
            weeks,
            weeks_raw,
            sl_dk,
            sl_max,
            status: if status.is_empty() {
                "active".to_owned()
            } else {
                status
            },
        });
    }

    if active_rows.is_empty() {
        return Err(XlsxError::NoActiveRows);
    }
    if distinct_terms.len() > 1 {
        let joined = distinct_terms.into_iter().collect::<Vec<_>>().join(", ");
        return Err(XlsxError::MultipleTerms(joined));
    }

    let term_code = distinct_terms
        .into_iter()
        .next()
        .ok_or_else(|| XlsxError::MissingHeaders("Kỳ (giá trị học kỳ bị trống)".to_owned()))?;

    for row in &mut active_rows {
        row.term_code = term_code.clone();
    }

    Ok(ParsedTimetableWorkbook {
        term_code,
        rows: active_rows,
        skipped_rows,
    })
}

/// Builds a minimal valid Stored-mode `.xlsx` archive in memory for testing.
#[cfg(test)]
pub fn build_test_xlsx(rows: &[&[&str]]) -> Vec<u8> {
    fn xml_escape(s: &str) -> String {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
    }
    fn col_letters(mut col: usize) -> String {
        let mut chars = Vec::new();
        loop {
            chars.push((b'A' + (col % 26) as u8) as char);
            if col < 26 {
                break;
            }
            col = col / 26 - 1;
        }
        chars.into_iter().rev().collect()
    }

    let mut sheet_xml = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>"#,
    );
    for (r_idx, row) in rows.iter().enumerate() {
        let rnum = r_idx + 1;
        sheet_xml.push_str(&format!(r#"<row r="{rnum}">"#));
        for (c_idx, val) in row.iter().enumerate() {
            let cref = format!("{}{}", col_letters(c_idx), rnum);
            sheet_xml.push_str(&format!(
                r#"<c r="{cref}" t="inlineStr"><is><t>{}</t></is></c>"#,
                xml_escape(val)
            ));
        }
        sheet_xml.push_str("</row>");
    }
    sheet_xml.push_str("</sheetData></worksheet>");

    let files: [(&str, &[u8]); 3] = [
        (
            "xl/workbook.xml",
            br#"<?xml version="1.0" encoding="UTF-8"?><workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Sheet1" sheetId="1" r:id="rId1"/></sheets></workbook>"#,
        ),
        (
            "xl/_rels/workbook.xml.rels",
            br#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/></Relationships>"#,
        ),
        ("xl/worksheets/sheet1.xml", sheet_xml.as_bytes()),
    ];

    let mut out = Vec::new();
    let mut cd = Vec::new();
    for (name, content) in files {
        let name_b = name.as_bytes();
        let offset = out.len() as u32;
        let len = content.len() as u32;
        // Local file header (stored method = 0, crc = 0 ok for test)
        out.extend_from_slice(b"PK\x03\x04");
        out.extend_from_slice(&20_u16.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&0_u32.to_le_bytes());
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&(name_b.len() as u16).to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(name_b);
        out.extend_from_slice(content);

        // Central directory header
        cd.extend_from_slice(b"PK\x01\x02");
        cd.extend_from_slice(&20_u16.to_le_bytes());
        cd.extend_from_slice(&20_u16.to_le_bytes());
        cd.extend_from_slice(&0_u16.to_le_bytes());
        cd.extend_from_slice(&0_u16.to_le_bytes());
        cd.extend_from_slice(&0_u16.to_le_bytes());
        cd.extend_from_slice(&0_u16.to_le_bytes());
        cd.extend_from_slice(&0_u32.to_le_bytes());
        cd.extend_from_slice(&len.to_le_bytes());
        cd.extend_from_slice(&len.to_le_bytes());
        cd.extend_from_slice(&(name_b.len() as u16).to_le_bytes());
        cd.extend_from_slice(&0_u16.to_le_bytes());
        cd.extend_from_slice(&0_u16.to_le_bytes());
        cd.extend_from_slice(&0_u16.to_le_bytes());
        cd.extend_from_slice(&0_u16.to_le_bytes());
        cd.extend_from_slice(&0_u32.to_le_bytes());
        cd.extend_from_slice(&offset.to_le_bytes());
        cd.extend_from_slice(name_b);
    }

    let cd_offset = out.len() as u32;
    let cd_size = cd.len() as u32;
    out.extend_from_slice(&cd);
    out.extend_from_slice(b"PK\x05\x06");
    out.extend_from_slice(&0_u16.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes());
    out.extend_from_slice(&(files.len() as u16).to_le_bytes());
    out.extend_from_slice(&(files.len() as u16).to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_valid_hust_xlsx_filters_cancelled_and_fixes_evening_and_weeks() {
        let header: &[&str] = &[
            "Kỳ",
            "Trường_Viện_Khoa",
            "Mã_lớp",
            "Mã_HP",
            "Tên_HP",
            "Thứ",
            "Thời_gian",
            "Kíp",
            "Tuần",
            "Phòng",
            "SLĐK",
            "SL_Max",
            "Trạng_thái",
        ];
        let r1: &[&str] = &[
            "20262",
            "TCNTT",
            "180001",
            "IT3080",
            "Mạng máy tính",
            "3",
            "1800-2000",
            "Chiều",
            "2-4,11.13",
            "C7-205 ",
            "75",
            "80",
            "Điều chỉnh ĐK",
        ];
        let r2: &[&str] = &[
            "20262",
            "TCNTT",
            "180002",
            "IT3080",
            "Mạng máy tính",
            "4",
            "0645-0910",
            "Sáng",
            "2-9",
            "D5-201",
            "0",
            "60",
            "Huỷ lớp",
        ];
        let bytes = build_test_xlsx(&[&["THỜI KHÓA BIỂU KỲ 20262"], header, r1, r2]);
        let wb = parse_timetable_xlsx(&bytes).expect("parse ok");
        assert_eq!(wb.term_code, "20262");
        assert_eq!(wb.rows.len(), 1);
        assert_eq!(wb.skipped_rows, 1);
        assert_eq!(wb.rows[0].unit_code.as_deref(), Some("SoICT"));
        assert_eq!(wb.rows[0].room_code, "C7-205");
        assert_eq!(wb.rows[0].building_code, "C7");
        assert_eq!(wb.rows[0].shift, "Tối");
        assert_eq!(wb.rows[0].weeks, vec![2, 3, 4, 11, 13]);
    }

    #[test]
    fn rejects_malformed_zip_and_missing_headers() {
        assert!(matches!(
            parse_timetable_xlsx(b"not a zip file"),
            Err(XlsxError::InvalidZipFormat)
        ));
        let bad_headers = build_test_xlsx(&[&["ColA", "ColB"], &["1", "2"]]);
        assert!(matches!(
            parse_timetable_xlsx(&bad_headers),
            Err(XlsxError::MissingHeaders(_))
        ));
    }

    #[test]
    fn parses_real_hust_tkb20261_xlsx_if_present() {
        let path = std::env::var("OUFM_TKB_XLSX_PATH")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| {
                std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../TKB20261-FULL.xlsx")
            });
        if !path.exists() {
            return;
        }
        let bytes = std::fs::read(&path).expect("read TKB20261-FULL.xlsx");
        let wb = parse_timetable_xlsx(&bytes).expect("parse real TKB20261-FULL.xlsx");
        assert_eq!(wb.term_code, "20261");
        assert_eq!(wb.rows.len(), 14_106);
        assert_eq!(wb.skipped_rows, 627);
    }
}
