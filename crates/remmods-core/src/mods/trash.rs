//! Moving a mod to the Trash (spec §5.3); `api_manage.rs` runs it. A folder row's item files
//! come home into it first, so one Trash entry holds the whole mod (PLAN §15).

use std::path::PathBuf;

use chrono::Local;

use super::details::resolve_ref;
use super::error::ModsError;
use super::item_files::{ItemPlace, OwnedItem, bring_home_ops, row_items};
use super::manage_target::{Managed, ModTarget, plain_path};
use super::meta_store::ModMeta;
use super::model::{ModKind, PayloadKind, ScanInput};
use super::payload::classify_payload;
use super::service::Refreshed;
use super::toggle_files::list_toggle_files;
use crate::Core;
use crate::platform::{self, TrashEnv, TrashKind};
use crate::safe_fs::{BatchOptions, FaultPlan, FsError, RenameOp, RetryMode, WriteGuard};

const ITEMS_HOME_LABEL: &str = "items_home";
const ITEMS_BACK_LABEL: &str = "items_back";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrashRequest {
    pub target: ModTarget,
    pub apply_while_running: bool,
}

#[derive(Clone, Debug)]
pub struct TrashOutcome {
    pub refreshed: Refreshed,
    pub key: String,
    pub items: u32,
    pub kind: TrashKind,
}

/// A folder row's item files out in the item folder, and the mod folder they come home into.
#[derive(Debug, Default)]
pub(crate) struct ItemsOut {
    pub folder: PathBuf,
    pub items: Vec<OwnedItem>,
}

/// What a refused trash reports as the entry's size (folder rows and archives).
pub(crate) fn trash_size(managed: &Managed<'_>) -> Option<u64> {
    match managed {
        Managed::Row(row) => row.size,
        Managed::Archive(entry) => Some(entry.size),
        Managed::Leftover(_) | Managed::Unmanaged(_) => None,
    }
}

impl Core {
    /// The item files of `managed` out in the item folder now. They come home into the mod
    /// folder before it is trashed or set aside, which needs the game closed (PLAN §15).
    pub(crate) fn items_to_bring_home(
        &self,
        guard: &WriteGuard<'_>,
        meta: &ModMeta,
        managed: &Managed<'_>,
        input: &ScanInput,
    ) -> Result<ItemsOut, ModsError> {
        let (Managed::Row(row), Some(dir)) = (managed, guard.scope().item_dir()) else {
            return Ok(ItemsOut::default());
        };
        if row.kind == ModKind::Loose {
            return Ok(ItemsOut::default());
        }
        let folder = plain_path(&row.path, input)?;
        let items: Vec<OwnedItem> = row_items(meta, row, &folder, Some(dir))
            .into_iter()
            .filter(|item| item.place == ItemPlace::Out)
            .collect();
        if !items.is_empty() && self.game_running_now() {
            return Err(ModsError::GameRunningItems);
        }
        Ok(ItemsOut { folder, items })
    }
}

/// Moves one checked entry to the Trash; a refused trash is `TrashUnavailable` with the size.
/// `out`: its item files, brought home into its folder first. Returns the number of items moved
/// and the kind of trash.
pub(crate) fn trash_managed(
    guard: &WriteGuard<'_>,
    env: &TrashEnv,
    input: &ScanInput,
    managed: &Managed<'_>,
    fault: Option<&FaultPlan>,
    out: &ItemsOut,
) -> Result<(u32, TrashKind), ModsError> {
    let items = trash_items(managed, input)?;
    let home = bring_items_home(guard, env, managed, out)?;
    let report = guard
        .trash_with_fault(env, &items, Local::now(), fault)
        .map_err(|error| {
            send_items_back(guard, &home);
            match error {
                FsError::TrashUnavailable { reason } => ModsError::TrashUnavailable {
                    reason,
                    size: trash_size(managed),
                },
                other => ModsError::Fs(other),
            }
        })?;
    let count = u32::try_from(report.items.len()).unwrap_or(u32::MAX);
    Ok((count, report.kind))
}

/// The trash is probed first, so a refused trash moves nothing.
fn bring_items_home(
    guard: &WriteGuard<'_>,
    env: &TrashEnv,
    managed: &Managed<'_>,
    out: &ItemsOut,
) -> Result<Vec<RenameOp>, ModsError> {
    let Some(dir) = guard.scope().item_dir() else {
        return Ok(Vec::new());
    };
    let folder = out.folder.as_path();
    let ops = bring_home_ops(&out.items, dir, folder);
    if ops.is_empty() {
        return Ok(ops);
    }
    match platform::trash_location(env, folder) {
        Ok(Ok(_)) => {}
        Ok(Err(reason)) => {
            return Err(ModsError::TrashUnavailable {
                reason,
                size: trash_size(managed),
            });
        }
        Err(error) => return Err(FsError::io("trash_location", folder, error).into()),
    }
    guard.rename_batch(&ops, &item_options(ITEMS_HOME_LABEL))?;
    Ok(ops)
}

/// After a failed trash the item files go back out; when that fails too they wait at home (the
/// next off and on moves them).
fn send_items_back(guard: &WriteGuard<'_>, home: &[RenameOp]) {
    if home.is_empty() {
        return;
    }
    let back: Vec<RenameOp> = home
        .iter()
        .map(|op| RenameOp {
            from: op.to.clone(),
            to: op.from.clone(),
            is_dir: false,
        })
        .collect();
    if let Err(error) = guard.rename_batch(&back, &item_options(ITEMS_BACK_LABEL)) {
        log::error!("item files stay in the mod folder after a failed trash: {error}");
    }
}

fn item_options(label: &'static str) -> BatchOptions {
    BatchOptions {
        label,
        retry: RetryMode::Normal,
        fault: None,
    }
}

/// Folder row → its folder; leftover → its folder; archive → its file; loose row → its group,
/// `.pak` first (a crash mid-group then leaves only inert companions behind).
pub(crate) fn trash_items(
    managed: &Managed<'_>,
    input: &ScanInput,
) -> Result<Vec<PathBuf>, ModsError> {
    match managed {
        Managed::Row(row) if row.kind == super::model::ModKind::Loose => {
            let mut files = list_toggle_files(row, input)?.files;
            files.sort_by_cached_key(|file| {
                let name = file.path.file_name().unwrap_or_default();
                (group_rank(name), name.as_encoded_bytes().to_vec())
            });
            Ok(files.into_iter().map(|file| file.path).collect())
        }
        Managed::Row(row) => Ok(vec![plain_path(&row.path, input)?]),
        Managed::Archive(entry) => Ok(vec![plain_path(
            &resolve_ref(input, &entry.mod_ref)?,
            input,
        )?]),
        Managed::Leftover(entry) => Ok(vec![plain_path(
            &resolve_ref(input, &entry.mod_ref)?,
            input,
        )?]),
        Managed::Unmanaged(_) => Err(ModsError::Stale),
    }
}

fn group_rank(name: &std::ffi::OsStr) -> u8 {
    match classify_payload(name).map(|payload| payload.kind) {
        Some(PayloadKind::Pak) => 0,
        Some(PayloadKind::Utoc) => 1,
        Some(PayloadKind::Ucas) => 2,
        Some(PayloadKind::Sig) => 3,
        None => 4,
    }
}
