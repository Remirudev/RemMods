//! Writing `modinfo.json` in a fixed, stable byte layout (spec §5.5, PLAN §7).

use std::fmt::Write as _;

use super::error::ModsError;
use super::manage_target::ModTarget;
use super::modinfo_save::save_modinfo;
use super::service::Refreshed;
use crate::{Core, CoreError};

pub const MODINFO_FIELD_MAX_CHARS: usize = 10_000;
pub(super) const FIELDS: [&str; 4] = ["Version", "Category", "Description", "Author"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModInfoEdit {
    pub version: String,
    pub category: String,
    pub description: String,
    pub author: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MetadataRequest {
    pub target: ModTarget,
    pub info: ModInfoEdit,
}

impl Core {
    /// No running check: the game never reads `modinfo.json`.
    pub fn mods_set_metadata(&self, request: &MetadataRequest) -> Result<Refreshed, CoreError> {
        check_lengths(&request.info)?;
        let ((), refreshed) = self.run_managed(|guard, input, content| {
            save_modinfo(guard, input, content, &request.target, &request.info)
        })?;
        Ok(refreshed)
    }
}

/// The exact bytes RemMods writes (PLAN §7). Pure.
pub fn modinfo_json(info: &ModInfoEdit) -> String {
    let values = [
        or_default(&info.version, "1.0"),
        or_default(&info.category, "Misc"),
        or_default(&info.description, ""),
        or_default(&info.author, "Unknown"),
    ];
    let mut out = String::from("{\n");
    for (index, (field, value)) in FIELDS.iter().zip(values).enumerate() {
        let comma = if index + 1 < FIELDS.len() { "," } else { "" };
        let _ = writeln!(
            out,
            "  \"{field}\": \"{}\"{comma}",
            escape_json_value(value)
        );
    }
    out.push('}');
    out
}

/// JSON string escaping for one value (without quotes): `\\`, backspace, tab, newline, form feed
/// and carriage return as short escapes; `"`, `&`, `'`, `+`, `<`, `>`, `` ` `` and everything else
/// outside printable ASCII as uppercase `\uXXXX` UTF-16 units. Pure.
pub fn escape_json_value(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for c in value.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\u{8}' => out.push_str("\\b"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\u{C}' => out.push_str("\\f"),
            '\r' => out.push_str("\\r"),
            '"' | '&' | '\'' | '+' | '<' | '>' | '`' => push_units(&mut out, c),
            ' '..='~' => out.push(c),
            _ => push_units(&mut out, c),
        }
    }
    out
}

fn push_units(out: &mut String, c: char) {
    let mut units = [0_u16; 2];
    for unit in c.encode_utf16(&mut units) {
        let _ = write!(out, "\\u{unit:04X}");
    }
}

fn or_default<'a>(value: &'a str, default: &'a str) -> &'a str {
    if value.trim().is_empty() {
        default
    } else {
        value
    }
}

fn check_lengths(info: &ModInfoEdit) -> Result<(), ModsError> {
    let fields = [
        ("version", &info.version),
        ("category", &info.category),
        ("description", &info.description),
        ("author", &info.author),
    ];
    for (field, value) in fields {
        if value.chars().count() > MODINFO_FIELD_MAX_CHARS {
            return Err(ModsError::FieldTooLong { field });
        }
    }
    Ok(())
}
