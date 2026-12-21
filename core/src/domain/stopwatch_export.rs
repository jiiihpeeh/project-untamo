use chrono::{DateTime, Utc};

use crate::models::{Timer, TimerKind};

use super::{format_stopwatch, lap_split};

pub const STOPWATCH_EXPORT_HEADERS: [&str; 7] = [
    "Session",
    "Created (UTC)",
    "Lap",
    "Lap Time",
    "Total Time",
    "Lap Time (ms)",
    "Total Time (ms)",
];

pub fn stopwatch_export_rows(timers: &[Timer]) -> Vec<[String; 7]> {
    let mut sessions: Vec<&Timer> = timers
        .iter()
        .filter(|timer| timer.kind == TimerKind::Stopwatch)
        .collect();
    sessions.sort_by(|left, right| {
        left.created
            .cmp(&right.created)
            .then_with(|| left.id.cmp(&right.id))
    });

    let mut rows = Vec::new();
    for session in sessions {
        let title = if session.title.trim().is_empty() {
            "Timer".to_owned()
        } else {
            session.title.trim().to_owned()
        };
        let created = format_created_utc(session.created);
        if session.laps.is_empty() {
            rows.push([
                title,
                created,
                "0".to_owned(),
                format_stopwatch(0),
                format_stopwatch(0),
                "0".to_owned(),
                "0".to_owned(),
            ]);
            continue;
        }
        for (index, total) in session.laps.iter().copied().enumerate() {
            let split = lap_split(&session.laps, index);
            rows.push([
                title.clone(),
                created.clone(),
                (index + 1).to_string(),
                format_stopwatch(split),
                format_stopwatch(total),
                split.to_string(),
                total.to_string(),
            ]);
        }
    }
    rows
}

pub fn format_created_utc(ms: i64) -> String {
    match DateTime::<Utc>::from_timestamp_millis(ms) {
        Some(value) => value.format("%Y-%m-%d %H:%M:%S UTC").to_string(),
        None => ms.to_string(),
    }
}

pub fn stopwatch_csv(timers: &[Timer]) -> String {
    let mut out = String::new();
    write_csv_row(&mut out, &STOPWATCH_EXPORT_HEADERS);
    for row in stopwatch_export_rows(timers) {
        let cells: Vec<&str> = row.iter().map(String::as_str).collect();
        write_csv_row(&mut out, &cells);
    }
    out
}

fn write_csv_row(out: &mut String, cells: &[&str]) {
    for (index, cell) in cells.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        let needs_quotes = cell.chars().any(|ch| matches!(ch, ',' | '"' | '\n' | '\r'));
        if needs_quotes {
            out.push('"');
            for ch in cell.chars() {
                if ch == '"' {
                    out.push('"');
                }
                out.push(ch);
            }
            out.push('"');
        } else {
            out.push_str(cell);
        }
    }
    out.push_str("\r\n");
}

#[cfg(feature = "native")]
pub fn stopwatch_xlsx(timers: &[Timer]) -> Vec<u8> {
    let rows = stopwatch_export_rows(timers);
    build_xlsx("Stopwatch", &STOPWATCH_EXPORT_HEADERS, &rows)
}

#[cfg(feature = "native")]
fn build_xlsx(sheet_name: &str, headers: &[&str], rows: &[[String; 7]]) -> Vec<u8> {
    let mut sheet = String::new();
    sheet.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>");
    sheet.push_str(
        "<worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\">",
    );
    sheet.push_str("<cols>");
    let widths = [28.0, 24.0, 8.0, 14.0, 14.0, 16.0, 16.0];
    for (index, width) in widths.iter().enumerate() {
        let column = index + 1;
        sheet.push_str(&format!(
            "<col min=\"{column}\" max=\"{column}\" width=\"{width}\" customWidth=\"1\"/>"
        ));
    }
    sheet.push_str("</cols><sheetData>");
    sheet.push_str("<row r=\"1\">");
    for (index, header) in headers.iter().enumerate() {
        sheet.push_str(&format!(
            "<c r=\"{}{}\" s=\"1\" t=\"inlineStr\"><is><t>{}</t></is></c>",
            column_name(index),
            1,
            xml_escape(header)
        ));
    }
    sheet.push_str("</row>");
    for (row_index, row) in rows.iter().enumerate() {
        let excel_row = row_index + 2;
        sheet.push_str(&format!("<row r=\"{excel_row}\">"));
        for (col_index, value) in row.iter().enumerate() {
            let reference = format!("{}{excel_row}", column_name(col_index));
            let numeric = matches!(col_index, 2 | 5 | 6) && value.parse::<f64>().is_ok();
            if numeric {
                sheet.push_str(&format!(
                    "<c r=\"{reference}\"><v>{}</v></c>",
                    xml_escape(value)
                ));
            } else {
                sheet.push_str(&format!(
                    "<c r=\"{reference}\" t=\"inlineStr\"><is><t xml:space=\"preserve\">{}</t></is></c>",
                    xml_escape(value)
                ));
            }
        }
        sheet.push_str("</row>");
    }
    sheet.push_str("</sheetData></worksheet>");

    let content_types = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
<Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
<Default Extension=\"xml\" ContentType=\"application/xml\"/>\
<Override PartName=\"/xl/workbook.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml\"/>\
<Override PartName=\"/xl/worksheets/sheet1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml\"/>\
<Override PartName=\"/xl/styles.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml\"/>\
</Types>";
    let rels = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"xl/workbook.xml\"/>\
</Relationships>";
    let workbook = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<workbook xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\">\
<sheets><sheet name=\"{}\" sheetId=\"1\" r:id=\"rId1\"/></sheets>\
</workbook>",
        xml_escape(sheet_name)
    );
    let workbook_rels = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet\" Target=\"worksheets/sheet1.xml\"/>\
<Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles\" Target=\"styles.xml\"/>\
</Relationships>";
    let styles = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<styleSheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\">\
<fonts count=\"2\"><font><sz val=\"11\"/><name val=\"Calibri\"/></font><font><b/><sz val=\"11\"/><name val=\"Calibri\"/></font></fonts>\
<fills count=\"1\"><fill><patternFill patternType=\"none\"/></fill></fills>\
<borders count=\"1\"><border/></borders>\
<cellStyleXfs count=\"1\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\"/></cellStyleXfs>\
<cellXfs count=\"2\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\" xfId=\"0\"/><xf numFmtId=\"0\" fontId=\"1\" fillId=\"0\" borderId=\"0\" xfId=\"0\" applyFont=\"1\"/></cellXfs>\
<cellStyles count=\"1\"><cellStyle name=\"Normal\" xfId=\"0\" builtinId=\"0\"/></cellStyles>\
</styleSheet>";

    build_zip(&[
        ("[Content_Types].xml", content_types.as_bytes().to_vec()),
        ("_rels/.rels", rels.as_bytes().to_vec()),
        ("xl/workbook.xml", workbook.into_bytes()),
        (
            "xl/_rels/workbook.xml.rels",
            workbook_rels.as_bytes().to_vec(),
        ),
        ("xl/styles.xml", styles.as_bytes().to_vec()),
        ("xl/worksheets/sheet1.xml", sheet.into_bytes()),
    ])
}

#[cfg(feature = "native")]
fn column_name(index: usize) -> String {
    let mut value = index + 1;
    let mut name = String::new();
    while value > 0 {
        let remainder = (value - 1) % 26;
        name.insert(0, (b'A' + remainder as u8) as char);
        value = (value - 1) / 26;
    }
    name
}

#[cfg(feature = "native")]
fn xml_escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            '\t' | '\n' | '\r' => out.push(ch),
            ch if ch >= ' ' => out.push(ch),
            _ => {}
        }
    }
    out
}

#[cfg(feature = "native")]
fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in bytes {
        crc ^= byte as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

#[cfg(feature = "native")]
fn build_zip(files: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    const DOS_TIME: u16 = 0;
    const DOS_DATE: u16 = 0x5A21; // 2025-01-01
    for (name, data) in files {
        let offset = out.len() as u32;
        let crc = crc32(data);
        let name_bytes = name.as_bytes();
        let size = data.len() as u32;
        out.extend_from_slice(&0x0403_4B50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0x0800u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&DOS_TIME.to_le_bytes());
        out.extend_from_slice(&DOS_DATE.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(data);

        central.extend_from_slice(&0x0201_4B50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&0x0800u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&DOS_TIME.to_le_bytes());
        central.extend_from_slice(&DOS_DATE.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u32.to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name_bytes);
    }
    let central_offset = out.len() as u32;
    let central_size = central.len() as u32;
    out.extend_from_slice(&central);
    let count = files.len() as u16;
    out.extend_from_slice(&0x0605_4B50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&central_size.to_le_bytes());
    out.extend_from_slice(&central_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_timer(title: &str, created: i64, laps: Vec<u64>) -> Timer {
        let mut timer = Timer::new_stopwatch(title, laps, created);
        timer.id = format!("id-{created}");
        timer
    }

    #[test]
    fn exports_stopwatch_rows_and_csv() {
        let timers = vec![
            sample_timer("Morning, \"Run\"", 0, vec![1_000, 2_500]),
            sample_timer("Later", 86_400_000, vec![500]),
            Timer {
                title: "Tea".to_owned(),
                kind: TimerKind::Countdown,
                ..Timer::default()
            },
        ];
        let rows = stopwatch_export_rows(&timers);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0][0], "Morning, \"Run\"");
        assert_eq!(rows[0][2], "1");
        assert_eq!(rows[0][3], "00:01.00");
        assert_eq!(rows[0][4], "00:01.00");
        assert_eq!(rows[0][5], "1000");
        assert_eq!(rows[0][6], "1000");
        assert_eq!(rows[1][2], "2");
        assert_eq!(rows[1][3], "00:01.50");
        assert_eq!(rows[1][4], "00:02.50");
        assert_eq!(rows[1][5], "1500");
        assert_eq!(rows[1][6], "2500");
        assert_eq!(rows[2][1], "1970-01-02 00:00:00 UTC");

        let csv = stopwatch_csv(&timers);
        assert!(csv.starts_with(
            "Session,Created (UTC),Lap,Lap Time,Total Time,Lap Time (ms),Total Time (ms)\r\n"
        ));
        assert!(csv.contains("\"Morning, \"\"Run\"\"\""));
        assert!(csv.contains("1970-01-01 00:00:00 UTC,1,00:01.00,00:01.00,1000,1000"));
        assert!(!csv.contains("Tea"));
    }

    #[cfg(feature = "native")]
    #[test]
    fn exports_xlsx_zip_with_sheet_content() {
        let timers = vec![sample_timer("Morning Run", 0, vec![1_000, 2_500])];
        let bytes = stopwatch_xlsx(&timers);
        assert!(bytes.starts_with(b"PK\x03\x04"));
        assert!(bytes.windows(4).any(|window| window == b"PK\x05\x06"));
        let text = String::from_utf8_lossy(&bytes);
        assert!(text.contains("xl/worksheets/sheet1.xml"));
        assert!(text.contains("Morning Run"));
        assert!(text.contains("Session"));
    }
}
