//! The loader's item files of an install (PLAN §15): what each one meets in the item folder, at
//! the inspection and again at the commit, and the commit's item moves and Trash list.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use super::error::{InstallBlock, InstallError, blocked};
use super::files::FileItem;
use super::issues::Issues;
use super::model::{IssueCode, ItemFile, ItemFileState};
use super::names_fix::file_name_issue;
use super::service::StoredFile;
use crate::mods::{FileNames, ItemPlace, ModMeta, ModRow, OwnedItem, ScanContent, locate, owners};
use crate::safe_fs::RenameOp;
use crate::safe_fs::names::fold_key;

/// The item folder and who owns what in it, read once per inspection or commit.
pub(crate) struct ItemContext {
    dir: Option<PathBuf>,
    present: FileNames,
    /// fold key → owning mod key (mods with a row only).
    owners: HashMap<String, String>,
    /// mod key → its recorded item names.
    owned: HashMap<String, Vec<String>>,
}

/// One pick's part of the commit: moves after the batch's folder ops, and what to trash first.
#[derive(Default)]
pub(crate) struct PickItems {
    pub(crate) ops: Vec<RenameOp>,
    pub(crate) trash: Vec<PathBuf>,
}

impl ItemContext {
    pub(crate) fn read(dir: Option<PathBuf>, meta: &ModMeta, content: &ScanContent) -> Self {
        let present = dir.as_deref().map(FileNames::list).unwrap_or_default();
        let owned = meta
            .mods
            .iter()
            .filter(|(_, entry)| !entry.tkmods.is_empty())
            .map(|(key, entry)| (key.clone(), entry.tkmods.clone()))
            .collect();
        Self {
            dir,
            present,
            owners: owners(meta, content),
            owned,
        }
    }

    pub(crate) fn dir(&self) -> Option<&Path> {
        self.dir.as_deref()
    }

    /// Where the item files of `row` (a mod being replaced) are now.
    pub(crate) fn items_of(&self, row: &ModRow) -> Vec<OwnedItem> {
        let names = self.owned.get(&row.key).map_or(&[][..], Vec::as_slice);
        locate(names, &row.path, self.dir.as_deref())
    }

    /// What `name` meets in the item folder; `replaced` is the replaced mod's key and items.
    pub(crate) fn state(
        &self,
        name: &str,
        replaced: Option<(&str, &[OwnedItem])>,
    ) -> (ItemFileState, Option<String>) {
        if self.dir.is_none() {
            return (ItemFileState::NoFolder, None);
        }
        let found = self.present.get(name);
        if found.is_empty() {
            return (ItemFileState::New, None);
        }
        if let Some((_, items)) = replaced {
            let swaps = found.len() == 1
                && items.iter().any(|item| {
                    item.place == ItemPlace::Out && item.disk_name.as_ref() == found.first()
                });
            if swaps {
                return (ItemFileState::Replaces, None);
            }
        }
        match self.owners.get(&fold_key(name)) {
            Some(owner) if replaced.is_none_or(|(key, _)| key != owner) => {
                (ItemFileState::Owned, Some(owner.clone()))
            }
            _ => (ItemFileState::Foreign, None),
        }
    }

    /// The files in the item folder fold-equal to `name`.
    fn found(&self, name: &str) -> Vec<PathBuf> {
        let Some(dir) = &self.dir else {
            return Vec::new();
        };
        self.present
            .get(name)
            .iter()
            .map(|found| dir.join(found))
            .collect()
    }
}

/// A candidate's item files: their states and issues, and the files to stage at the top level of
/// the mod folder (none without an item folder).
pub(crate) fn plan_item_files(
    ctx: &ItemContext,
    found: &[&FileItem],
    replaced: Option<(&str, &[OwnedItem])>,
    issues: &mut Issues,
) -> (Vec<ItemFile>, Vec<StoredFile>) {
    let mut infos = Vec::new();
    let mut stored = Vec::new();
    let mut seen = HashSet::new();
    for item in found {
        let name = item.path.last().cloned().unwrap_or_default();
        if !seen.insert(fold_key(&name)) {
            issues.block(IssueCode::ItemFileDuplicate, &item.display);
            continue;
        }
        if file_name_issue(&name).is_some() {
            issues.block(IssueCode::InvalidName, &item.display);
            continue;
        }
        let (state, owner) = ctx.state(&name, replaced);
        match state {
            ItemFileState::NoFolder => issues.warn(IssueCode::ItemFolderMissing, &name),
            ItemFileState::Foreign => issues.warn(IssueCode::ItemFileForeign, &name),
            ItemFileState::Owned => issues.block(IssueCode::ItemFileOwned, &name),
            ItemFileState::New | ItemFileState::Replaces => {}
        }
        if state != ItemFileState::NoFolder {
            stored.push(StoredFile {
                index: item.index,
                dest: vec![name.clone()],
                live_payload: false,
                size: item.size,
                mtime: item.mtime,
            });
        }
        infos.push(ItemFile { name, state, owner });
    }
    (infos, stored)
}

/// The commit's item part of one pick, checked again on the fresh scan:
/// the replaced mod's Out items come home into its set-aside folder, the new ones go out when
/// the mod is on, and same-name files RemMods did not install go to the Trash first (only with
/// `replace_items`). Anything else that changed since the inspection is `TargetChanged`.
pub(crate) fn pick_items(
    ctx: &ItemContext,
    names: &[String],
    replaced: Option<(&ModRow, &Path)>,
    target: &Path,
    send_out: bool,
    replace_items: bool,
) -> Result<PickItems, InstallError> {
    let changed = || blocked(InstallBlock::TargetChanged);
    let mut part = PickItems::default();
    let old_items = replaced
        .map(|(row, _)| ctx.items_of(row))
        .unwrap_or_default();
    if let (Some(dir), Some((_, aside))) = (ctx.dir(), replaced) {
        part.ops
            .extend(crate::mods::bring_home_ops(&old_items, dir, aside));
    }
    if names.is_empty() {
        return Ok(part);
    }
    let dir = ctx.dir().ok_or_else(changed)?;
    let old = replaced.map(|(row, _)| (row.key.as_str(), old_items.as_slice()));
    for name in names {
        match ctx.state(name, old).0 {
            ItemFileState::New | ItemFileState::Replaces => {}
            ItemFileState::Foreign if replace_items => part.trash.extend(ctx.found(name)),
            ItemFileState::Foreign | ItemFileState::Owned | ItemFileState::NoFolder => {
                return Err(changed());
            }
        }
        if send_out {
            part.ops.push(RenameOp {
                from: target.join(name),
                to: dir.join(name),
                is_dir: false,
            });
        }
    }
    Ok(part)
}
