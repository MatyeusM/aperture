//! Parsing of external-tool listing output (`7z l -slt`).

use std::time::{Duration, SystemTime};

use crate::ArchiveEntry;

/// Parse `7z l -slt -ba` output. Exposed for tests; the format is a sequence
/// of `Key = Value` blocks separated by blank lines or dashes.
pub(super) fn parse_7z_listing(text: &str) -> Vec<ArchiveEntry> {
    let mut entries = Vec::new();
    let mut current: Option<ArchiveEntry> = None;

    for line in text.lines() {
        let line = line.trim_end_matches('\r');
        if line.is_empty() || line.starts_with("----------") {
            if let Some(entry) = current.take() {
                entries.push(entry);
            }
            continue;
        }

        let Some((key, value)) = line.split_once(" = ") else {
            continue;
        };
        let value = value.trim();

        if key == "Path" {
            if let Some(entry) = current.take() {
                entries.push(entry);
            }
            current = Some(ArchiveEntry::from_raw(value));
            continue;
        }

        let Some(entry) = current.as_mut() else {
            continue;
        };

        match key {
            "Folder" => entry.is_dir = value == "+" || value.eq_ignore_ascii_case("true"),
            "Size" => entry.size = value.parse().unwrap_or(0),
            "Packed Size" => entry.compressed_size = value.parse().ok(),
            "Modified" => entry.modified = parse_tool_time(value),
            "Encrypted" => {
                entry.encrypted = value == "+" || value.eq_ignore_ascii_case("true");
            }
            "Attributes" => {
                if let Some(attributes) = value
                    .split_whitespace()
                    .last()
                    .filter(|attributes| attributes.len() == 10)
                {
                    entry.mode = parse_unix_mode(attributes);
                    entry.is_dir |= attributes.starts_with('d');
                    entry.is_symlink |= attributes.starts_with('l');
                }
            }
            "Symbolic Link" | "Hard Link" => {
                entry.is_symlink |= !value.is_empty();
            }
            _ => {}
        }
    }

    if let Some(entry) = current.take() {
        entries.push(entry);
    }

    entries
}

fn parse_tool_time(value: &str) -> Option<SystemTime> {
    if value.len() < 19 {
        return None;
    }
    // Byte-index slicing panics when byte 19 splits a multi-byte
    // character in tool output; `get` returns None instead.
    let prefix = value.get(..19)?;
    let bytes = prefix.as_bytes();
    if bytes[4] != b'-'
        || bytes[7] != b'-'
        || bytes[10] != b' '
        || bytes[13] != b':'
        || bytes[16] != b':'
    {
        return None;
    }
    let field = |start: usize, len: usize| -> Option<i64> {
        let digits = std::str::from_utf8(bytes.get(start..start + len)?).ok()?;
        if !digits.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        digits.parse().ok()
    };
    let secs = crate::epoch_seconds_from_civil(
        field(0, 4)?,
        field(5, 2)? as u32,
        field(8, 2)? as u32,
        field(11, 2)? as u32,
        field(14, 2)? as u32,
        field(17, 2)? as u32,
    )?;
    if secs >= 0 {
        SystemTime::UNIX_EPOCH.checked_add(Duration::new(secs as u64, 0))
    } else {
        SystemTime::UNIX_EPOCH.checked_sub(Duration::new(secs.unsigned_abs(), 0))
    }
}

pub(super) fn parse_unix_mode(value: &str) -> Option<u32> {
    let mut characters = value.chars();
    let kind = characters.next()?;
    let type_bits = match kind {
        'd' => 0o040000,
        'l' => 0o120000,
        '-' => 0o100000,
        _ => return None,
    };

    let permissions: Vec<char> = characters.collect();
    if permissions.len() != 9 {
        return None;
    }

    let mut mode = type_bits;
    for (index, character) in permissions.iter().enumerate() {
        let bit = match character {
            'r' => 4,
            'w' => 2,
            'x' => 1,
            '-' => 0,
            _ => return None,
        };
        mode |= bit << (6 - 3 * (index / 3));
    }
    Some(mode)
}
