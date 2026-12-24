#![forbid(unsafe_code)]

use std::env;
use std::fs;
use std::path::PathBuf;

const ANIMATED_PARTS: &[(&str, &str)] = &[
    ("clang", "clang"),
    ("bell_right_mount", "bell-right-mount"),
    ("bell_right", "bell-right"),
    ("bell_left", "bell-left"),
    ("bell_left_mount", "bell-left-mount"),
    ("leg_right", "leg-right"),
    ("leg_left", "leg-left"),
    ("bell_holder", "bell-holder"),
    ("hourHand", "hour-hand"),
    ("minuteHand", "minute-hand"),
];

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let source = manifest_dir.join("../native-gui/assets/icons/alarm-clock.svg");
    println!("cargo:rerun-if-changed={}", source.display());
    let svg = fs::read_to_string(&source).expect("failed to read canonical alarm-clock.svg");

    for (prefix, file_name) in [("nav", "alarm_clock_nav.svg"), ("alarm", "alarm_clock_alarm.svg")] {
        let generated = build_variant(&svg, prefix);
        let out_path = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR")).join(file_name);
        fs::write(out_path, generated).expect("failed to write generated alarm clock SVG");
    }
}

fn build_variant(svg: &str, prefix: &str) -> String {
    let prepared = hoist_bell_mounts(svg).expect("failed to hoist bell mounts");
    let (defs, elements) = split_top_level(&prepared).expect("unexpected alarm clock SVG structure");

    let mut ids: Vec<&str> = defs_and_ids(&prepared).into_iter().collect();
    ids.sort_by_key(|id| std::cmp::Reverse(id.len()));

    let mut body = String::new();
    body.push_str("<g class=\"clock-root\" data-part=\"root\">");
    for (id, markup) in elements {
        if let Some((_, class_suffix)) = ANIMATED_PARTS.iter().find(|(part, _)| *part == id) {
            body.push_str("<g class=\"clock-part clock-");
            body.push_str(class_suffix);
            body.push_str("\" data-part=\"");
            body.push_str(id);
            body.push_str("\">");
            body.push_str(markup);
            body.push_str("</g>");
        } else {
            body.push_str(markup);
        }
    }
    body.push_str("</g>");

    let mut combined = format!("{defs}{body}");
    for id in ids {
        let prefixed = format!("{prefix}-{id}");
        combined = combined.replace(
            &format!("id=\"{id}\""),
            &format!("id=\"{prefixed}\""),
        );
        combined = combined.replace(
            &format!("url(#{id})"),
            &format!("url(#{prefixed})"),
        );
        combined = combined.replace(
            &format!("href=\"#{id}\""),
            &format!("href=\"#{prefixed}\""),
        );
    }
    // Collapse whitespace between tags; the clock SVG contains no text nodes.
    let combined = collapse_tag_whitespace(&combined);

    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" viewBox=\"0 0 222.62 303.61\" class=\"untamo-clock-svg\" preserveAspectRatio=\"xMidYMid meet\" aria-hidden=\"true\" focusable=\"false\">{combined}</svg>"
    )
}

fn defs_and_ids(svg: &str) -> Vec<&str> {
    let mut ids = Vec::new();
    let mut rest = svg;
    while let Some(start) = rest.find("id=\"") {
        let after = &rest[start + 4..];
        let Some(end) = after.find('"') else {
            break;
        };
        ids.push(&after[..end]);
        rest = &after[end + 1..];
    }
    ids
}

fn collapse_tag_whitespace(markup: &str) -> String {
    let mut out = String::with_capacity(markup.len());
    let mut in_quotes = false;
    let mut quote = b'"';
    let mut last_was_space = false;
    let bytes = markup.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        if in_quotes {
            out.push(c as char);
            if c == quote {
                in_quotes = false;
            }
            i += 1;
            continue;
        }
        if c == b'"' || c == b'\'' {
            in_quotes = true;
            quote = c;
            out.push(c as char);
            last_was_space = false;
            i += 1;
            continue;
        }
        if c == b'>' {
            out.push('>');
            last_was_space = false;
            i += 1;
            // Skip whitespace immediately following a tag close.
            while i < bytes.len() && matches!(bytes[i], b' ' | b'\n' | b'\r' | b'\t') {
                i += 1;
            }
            continue;
        }
        if matches!(c, b' ' | b'\n' | b'\r' | b'\t') {
            // Outside quotes, keep a single space only between attributes.
            let next_is_space = i + 1 < bytes.len()
                && matches!(bytes[i + 1], b' ' | b'\n' | b'\r' | b'\t');
            if !last_was_space && !next_is_space {
                out.push(' ');
                last_was_space = true;
            }
            i += 1;
            continue;
        }
        out.push(c as char);
        last_was_space = false;
        i += 1;
    }
    out
}

/// Returns the next tag range in `svg`, skipping comments.
fn next_tag(svg: &str, from: usize) -> Option<(usize, usize)> {
    let bytes = svg.as_bytes();
    let mut i = from;
    while i < bytes.len() {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        if svg[i..].starts_with("<!--") {
            i += 4 + svg[i + 4..].find("-->")? + 3;
            continue;
        }
        let mut j = i;
        let mut quote = 0u8;
        while j < bytes.len() {
            let c = bytes[j];
            if quote != 0 {
                if c == quote {
                    quote = 0;
                }
            } else if c == b'"' || c == b'\'' {
                quote = c;
            } else if c == b'>' {
                break;
            }
            j += 1;
        }
        if j >= bytes.len() {
            return None;
        }
        return Some((i, j + 1));
    }
    None
}

/// Returns the byte range of the first element with `id`, including its
/// children for non-self-closing elements.
fn find_element_range(svg: &str, id: &str) -> Option<(usize, usize)> {
    let mut cursor = 0;
    while let Some((start, end)) = next_tag(svg, cursor) {
        let tag = &svg[start..end];
        let closing = tag.starts_with("</");
        let special = tag.starts_with("<?") || tag.starts_with("<!");
        if !closing && !special && tag_id(tag) == Some(id) {
            if tag.ends_with("/>") {
                return Some((start, end));
            }
            let mut depth = 1usize;
            let mut scan = end;
            while let Some((inner_start, inner_end)) = next_tag(svg, scan) {
                let inner = &svg[inner_start..inner_end];
                if inner.starts_with("</") {
                    depth -= 1;
                    if depth == 0 {
                        return Some((start, inner_end));
                    }
                } else if !inner.starts_with("<?")
                    && !inner.starts_with("<!")
                    && !inner.ends_with("/>")
                {
                    depth += 1;
                }
                scan = inner_end;
            }
            return None;
        }
        cursor = end;
    }
    None
}

/// The mounting stubs are rects inside the bell groups in the source SVG.
/// Hoist them to top-level synthetic groups so they can be transformed
/// independently while keeping their original base placement and z-order.
fn hoist_bell_mounts(svg: &str) -> Option<String> {
    let (right_start, right_end) = find_element_range(svg, "rect11611")?;
    let (left_start, left_end) = find_element_range(svg, "rect3855")?;
    let right_rect = &svg[right_start..right_end];
    let left_rect = &svg[left_start..left_end];

    let (first, second) = if right_start < left_start {
        ((right_start, right_end), (left_start, left_end))
    } else {
        ((left_start, left_end), (right_start, right_end))
    };
    let mut without = String::with_capacity(svg.len());
    without.push_str(&svg[..first.0]);
    without.push_str(&svg[first.1..second.0]);
    without.push_str(&svg[second.1..]);
    if find_element_range(&without, "rect11611").is_some()
        || find_element_range(&without, "rect3855").is_some()
    {
        return None;
    }

    let (right_insert, _) = find_element_range(&without, "bell_right")?;
    let (left_insert, _) = find_element_range(&without, "leg_right")?;
    let right_mount = format!(
        "<g id=\"bell_right_mount\"><g transform=\"translate(23.429 -147.99)\">{right_rect}</g></g>\n  "
    );
    let left_mount = format!("<g id=\"bell_left_mount\">{left_rect}</g>\n  ");
    let mut insertions = [
        (right_insert, right_mount.as_str()),
        (left_insert, left_mount.as_str()),
    ];
    insertions.sort_by_key(|(position, _)| *position);
    let mut out = String::with_capacity(without.len() + right_mount.len() + left_mount.len());
    let mut cursor = 0;
    for (position, markup) in insertions {
        out.push_str(&without[cursor..position]);
        out.push_str(markup);
        cursor = position;
    }
    out.push_str(&without[cursor..]);
    if find_element_range(&out, "bell_right_mount").is_none()
        || find_element_range(&out, "bell_left_mount").is_none()
    {
        return None;
    }
    Some(out)
}

fn tag_id(tag: &str) -> Option<&str> {
    let marker = "id=\"";
    let start = tag.find(marker)? + marker.len();
    let end = tag[start..].find('"')? + start;
    Some(&tag[start..end])
}

/// Returns the `<defs>` block and top-level element markup in document order,
/// keyed by `id`.
fn split_top_level(svg: &str) -> Option<(&str, Vec<(&str, &str)>)> {
    let defs_start = svg.find("<defs")?;
    let defs_end_rel = svg[defs_start..].find("</defs>")?;
    let defs_end = defs_start + defs_end_rel + "</defs>".len();
    let defs = &svg[defs_start..defs_end];
    let body_end = svg.rfind("</svg>")?;
    if body_end < defs_end {
        return None;
    }
    let body = &svg[defs_end..body_end];
    let bytes = body.as_bytes();
    let mut elements = Vec::new();
    let mut depth = 0usize;
    let mut start = 0usize;
    let mut i = 0usize;

    while i < bytes.len() {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        if body[i..].starts_with("<!--") {
            let end = body[i + 4..].find("-->").map(|pos| i + 4 + pos + 3)?;
            i = end;
            continue;
        }
        let mut j = i;
        let mut quote = 0u8;
        while j < bytes.len() {
            let c = bytes[j];
            if quote != 0 {
                if c == quote {
                    quote = 0;
                }
            } else if c == b'"' || c == b'\'' {
                quote = c;
            } else if c == b'>' {
                break;
            }
            j += 1;
        }
        if j >= bytes.len() {
            return None;
        }
        let tag_end = j + 1;
        let tag = &body[i..tag_end];
        let closing = tag.starts_with("</");
        let special = tag.starts_with("<?") || tag.starts_with("<!");
        let self_closing = tag.ends_with("/>");

        if depth == 0 {
            if !closing && !special {
                start = i;
                if self_closing {
                    if let Some(id) = tag_id(tag) {
                        elements.push((id, tag));
                    }
                } else {
                    depth = 1;
                }
            }
        } else if !special {
            if closing {
                depth -= 1;
                if depth == 0 {
                    let element = &body[start..tag_end];
                    if let Some(id) = tag_id(element) {
                        elements.push((id, element));
                    }
                }
            } else if !self_closing {
                depth += 1;
            }
        }
        i = tag_end;
    }
    Some((defs, elements))
}
