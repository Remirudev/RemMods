//! The TKData Mod Loader's item files a mod owns (PLAN §15): where each one is now, who owns
//! which name, and the moves between the mod's own folder and the loader's item folder. Read-only;
//! the moves run in the callers' batches.

use std::collections::HashMap;
use std::ffi::OsString;
use std::fs;
use std::path::Path;

use super::meta_store::ModMeta;
use super::model::{ModKind, ModRow, ScanContent};
use crate::platform;
use crate::safe_fs::RenameOp;
use crate::safe_fs::names::{fold_key, key_text};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemPlace {
    /// In the loader's item folder, where the loader reads it.
    Out,
    /// At the top level of the mod's own folder, where the loader never looks.
    Home,
    /// In both places, or twice in one (case variants): nothing moves it.
    Both,
    Missing,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnedItem {
    /// The name as recorded in `mod-meta.json`.
    pub name: String,
    pub place: ItemPlace,
    /// The on-disk spelling where it was found (Out or Home only).
    pub disk_name: Option<OsString>,
}

/// The regular files of one folder by fold key; a missing folder lists nothing.
#[derive(Debug, Default)]
pub(crate) struct FileNames(HashMap<String, Vec<OsString>>);

impl FileNames {
    pub(crate) fn list(folder: &Path) -> FileNames {
        let mut names: HashMap<String, Vec<OsString>> = HashMap::new();
        let Ok(entries) = platform::fs_path(folder).and_then(fs::read_dir) else {
            return FileNames(names);
        };
        for entry in entries.flatten() {
            let is_file = entry
                .file_type()
                .is_ok_and(|kind| kind.is_file() && !kind.is_symlink());
            if is_file {
                let name = entry.file_name();
                names
                    .entry(fold_key(&key_text(&name)))
                    .or_default()
                    .push(name);
            }
        }
        FileNames(names)
    }

    /// Every on-disk name fold-equal to `name`.
    pub(crate) fn get(&self, name: &str) -> &[OsString] {
        self.0.get(&fold_key(name)).map_or(&[], Vec::as_slice)
    }
}

/// Where each owned name is: `home` is the mod folder now, `item_dir` the scope's item folder.
pub(crate) fn locate(names: &[String], home: &Path, item_dir: Option<&Path>) -> Vec<OwnedItem> {
    if names.is_empty() {
        return Vec::new();
    }
    let at_home = FileNames::list(home);
    let out = item_dir.map(FileNames::list).unwrap_or_default();
    names
        .iter()
        .map(|name| {
            let (place, disk_name) = match (at_home.get(name), out.get(name)) {
                ([], []) => (ItemPlace::Missing, None),
                ([one], []) => (ItemPlace::Home, Some(one.clone())),
                ([], [one]) => (ItemPlace::Out, Some(one.clone())),
                _ => (ItemPlace::Both, None),
            };
            OwnedItem {
                name: name.clone(),
                place,
                disk_name,
            }
        })
        .collect()
}

/// The items of `row` (none for a loose row, which has no folder of its own).
pub(crate) fn row_items(
    meta: &ModMeta,
    row: &ModRow,
    home: &Path,
    item_dir: Option<&Path>,
) -> Vec<OwnedItem> {
    if row.kind == ModKind::Loose {
        return Vec::new();
    }
    locate(meta.item_files(&row.key), home, item_dir)
}

/// Moves of the Out items into `home`, the mod folder as it is when these ops run.
pub(crate) fn bring_home_ops(items: &[OwnedItem], item_dir: &Path, home: &Path) -> Vec<RenameOp> {
    moves(items, ItemPlace::Out, item_dir, home)
}

/// Moves of the Home items from `home`, the mod folder as it is when these ops run.
pub(crate) fn send_out_ops(items: &[OwnedItem], home: &Path, item_dir: &Path) -> Vec<RenameOp> {
    moves(items, ItemPlace::Home, home, item_dir)
}

fn moves(items: &[OwnedItem], place: ItemPlace, from: &Path, to: &Path) -> Vec<RenameOp> {
    items
        .iter()
        .filter(|item| item.place == place)
        .filter_map(|item| item.disk_name.as_ref())
        .map(|name| RenameOp {
            from: from.join(name),
            to: to.join(name),
            is_dir: false,
        })
        .collect()
}

/// Who owns each item file name (fold key → mod key). Only mods with a row in `content` count:
/// a trashed mod's names belong to nobody.
pub(crate) fn owners(meta: &ModMeta, content: &ScanContent) -> HashMap<String, String> {
    let mut owners = HashMap::new();
    for (key, entry) in &meta.mods {
        if entry.tkmods.is_empty() || !content.rows.iter().any(|row| row.key == *key) {
            continue;
        }
        for name in &entry.tkmods {
            owners.entry(fold_key(name)).or_insert_with(|| key.clone());
        }
    }
    owners
}
