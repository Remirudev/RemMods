//! Saving one row's `modinfo.json` (PLAN §7): the name the file already has, a backup when the
//! rewrite would drop something, then one atomic write through the guard. The metadata edit and
//! the author asked for at install time (PLAN §15) both go through here.

use std::path::{Path, PathBuf};

use super::error::ModsError;
use super::listing::Lister;
use super::manage_target::{ManageAction, Managed, ModTarget, plain_path, resolve_managed};
use super::metadata::{MODINFO_MAX_BYTES, decode_modinfo_text};
use super::model::{ModInfo, ScanContent, ScanInput};
use super::modinfo_write::{FIELDS, ModInfoEdit, modinfo_json};
use crate::CoreError;
use crate::safe_fs::{FsError, WriteGuard};

const MODINFO_FILE: &str = "modinfo.json";

/// Writes `info` as the `modinfo.json` of the row `target` names in `content`.
pub(crate) fn save_modinfo(
    guard: &WriteGuard<'_>,
    input: &ScanInput,
    content: &ScanContent,
    target: &ModTarget,
    info: &ModInfoEdit,
) -> Result<(), CoreError> {
    let managed = resolve_managed(content, target)?;
    managed.check(ManageAction::Metadata)?;
    let Managed::Row(row) = managed else {
        return Err(ModsError::Stale.into());
    };
    let folder = plain_path(&row.path, input)?;
    let path = modinfo_path(&row.path, &folder)?;
    if needs_backup(&path)? {
        guard.backup_mod_file(&path)?;
    }
    guard.write_mod_file(&path, modinfo_json(info).as_bytes())?;
    Ok(())
}

/// The row's own fields (what the archive shipped, or the defaults) with `author` in its place.
/// Pure.
pub(crate) fn with_author(info: &ModInfo, author: &str) -> ModInfoEdit {
    ModInfoEdit {
        version: info.version.clone(),
        category: info.category.clone(),
        description: info.description.clone(),
        author: author.to_owned(),
    }
}

/// The exact `modinfo.json`, else the single ASCII-case-insensitive variant, else a new
/// `modinfo.json`; several variants → `ModinfoAmbiguous`.
fn modinfo_path(fs_folder: &Path, plain_folder: &Path) -> Result<PathBuf, ModsError> {
    let entries = Lister::default()
        .list(fs_folder)
        .map_err(|error| FsError::io("list", plain_folder, error))?;
    let matches: Vec<_> = entries
        .iter()
        .filter(|entry| entry.kind.is_file_like())
        .filter(|entry| {
            entry
                .name
                .as_encoded_bytes()
                .eq_ignore_ascii_case(MODINFO_FILE.as_bytes())
        })
        .collect();
    if matches.iter().any(|entry| entry.name == MODINFO_FILE) {
        return Ok(plain_folder.join(MODINFO_FILE));
    }
    match matches.as_slice() {
        [] => Ok(plain_folder.join(MODINFO_FILE)),
        [single] => Ok(plain_folder.join(&single.name)),
        _ => Err(ModsError::ModinfoAmbiguous),
    }
}

/// An existing file that is invalid, too large or has keys the rewrite would drop.
fn needs_backup(path: &Path) -> Result<bool, ModsError> {
    let fs_path =
        crate::platform::fs_path(path).map_err(|error| FsError::io("read", path, error))?;
    let bytes = match std::fs::read(fs_path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(FsError::io("read", path, error).into()),
    };
    if bytes.len() > MODINFO_MAX_BYTES {
        return Ok(true);
    }
    let text = decode_modinfo_text(&bytes);
    let plain = match serde_json::from_str::<serde_json::Value>(&text) {
        Ok(serde_json::Value::Object(map)) => map.iter().all(|(key, value)| {
            FIELDS.contains(&key.as_str()) && (value.is_string() || value.is_null())
        }),
        _ => false,
    };
    Ok(!plain)
}
