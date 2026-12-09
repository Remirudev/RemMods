//! The read-only half of an install (spec §5.3): from a listing to an `Inspection`. Writes
//! nothing.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use super::candidates::{CandidateInput, build_candidates};
use super::detect_root::detect_root;
use super::files::{FileItem, Files, collect_files, folded_path};
use super::issues::{Issues, count};
use super::items::ItemContext;
use super::model::{
    Candidate, InspectOptions, Inspection, IssueCode, IssueSeverity, RootReason, VariantGroup,
};
use super::plan::{PlanFile, plan_candidates};
use super::service::StoredInspection;
use crate::archive::{Entry, EntryKind, Listing, SourceFingerprint};
use crate::mods::{RootKind, ScanContent, ScanInput};
use crate::platform;
use crate::safe_fs::is_item_file_name;

/// Space headroom: an install needs 1.1 × its bytes.
pub(crate) fn needs_space(bytes: u64) -> u64 {
    bytes.saturating_add(bytes / 10)
}

pub(crate) struct InspectInput<'a> {
    pub(crate) source: &'a Path,
    pub(crate) folder: bool,
    pub(crate) fingerprint: Option<SourceFingerprint>,
    pub(crate) source_name: String,
    pub(crate) source_stem: String,
    pub(crate) options: &'a InspectOptions,
    pub(crate) listing: &'a Listing,
    pub(crate) entries: &'a [Entry],
    pub(crate) content: &'a ScanContent,
    pub(crate) scan_input: &'a ScanInput,
    pub(crate) available_override: Option<u64>,
    pub(crate) items: &'a ItemContext,
}

pub(crate) fn inspect(input: &InspectInput<'_>) -> StoredInspection {
    let mut issues = Issues::default();
    let root = input.options.root.unwrap_or(RootKind::Standard);
    let mut inspection = Inspection {
        id: format!("insp-{}", uuid::Uuid::new_v4().simple()),
        source_name: input.source_name.clone(),
        format: input.listing.format,
        encoding: input.options.encoding,
        legacy_names: false,
        entries: count(input.entries.len()),
        files: count(
            input
                .entries
                .iter()
                .filter(|entry| entry.kind == EntryKind::File)
                .count(),
        ),
        total_bytes: input
            .entries
            .iter()
            .filter(|entry| entry.kind == EntryKind::File)
            .map(|entry| entry.size)
            .sum(),
        detected_root: RootKind::Standard,
        root_reason: RootReason::Default,
        root,
        roots: vec![root],
        candidates: Vec::new(),
        groups: Vec::new(),
        clashes: Vec::new(),
        issues: Vec::new(),
        blocked: false,
        available_bytes: None,
    };
    let mut stored = StoredInspection {
        source: input.source.to_path_buf(),
        folder: input.folder,
        fingerprint: input.fingerprint,
        entry_count: input.listing.entries.len(),
        candidates: Vec::new(),
        clash_members: Vec::new(),
        inspection: inspection.clone(),
    };
    if let Some(files) = collect_files(input.listing, input.entries, &mut issues) {
        inspection.legacy_names = files.legacy;
        plan_files(input, files, &mut inspection, &mut stored, &mut issues);
    }
    inspection.blocked = issues.blocked();
    inspection.issues = issues.into_list();
    stored.inspection = inspection;
    stored
}

fn plan_files(
    input: &InspectInput<'_>,
    files: Files,
    inspection: &mut Inspection,
    stored: &mut StoredInspection,
    issues: &mut Issues,
) {
    inspection.clashes = files.clashes;
    stored.clash_members = files.clash_members;
    let paths: Vec<Vec<String>> = files.items.iter().map(|item| item.path.clone()).collect();
    check_file_folder_overlap(&files.items, issues);
    let detection = detect_root(&paths);
    for code in &detection.blocks {
        let path = match code {
            IssueCode::MixedRoots => detection
                .unrooted
                .and_then(|index| files.items.get(index))
                .map_or("", |item| item.display.as_str()),
            _ => "",
        };
        issues.block(*code, path);
    }
    let (mut stray_items, outside): (Vec<&FileItem>, Vec<&FileItem>) = files
        .items
        .iter()
        .zip(&detection.placed)
        .filter(|(_, placed)| placed.is_none())
        .map(|(item, _)| item)
        .partition(|item| is_item_file(item));
    if let Some(first) = outside.first() {
        let n = count(outside.len());
        issues.add_count(
            IssueSeverity::Info,
            IssueCode::OutsideRoot,
            &first.display,
            n,
        );
    }
    inspection.detected_root = detection.kind;
    inspection.root_reason = detection.reason;
    inspection.root = detection.kind;
    // A chosen root moves a single-root archive; several roots stay where the archive puts them.
    let several = detection.roots.len() > 1;
    if let Some(chosen) = input.options.root
        && !several
    {
        inspection.root = chosen;
        inspection.root_reason = RootReason::Chosen;
    }
    inspection.roots = if several {
        detection.roots.clone()
    } else {
        vec![inspection.root]
    };
    let mut items = Vec::new();
    let mut source_paths = Vec::new();
    let mut plan_input = Vec::new();
    for (item, placed) in files.items.iter().zip(detection.placed) {
        if let Some((kind, path)) = placed {
            let root = if several { kind } else { inspection.root };
            plan_input.push(PlanFile {
                root,
                path: path.clone(),
            });
            source_paths.push(item.path.clone());
            items.push(FileItem {
                path,
                ..item.clone()
            });
        }
    }
    let plan = plan_candidates(&plan_input, &input.source_stem);
    let (extra_items, extra_files): (Vec<usize>, Vec<usize>) = plan
        .extra_files
        .iter()
        .copied()
        .partition(|&index| is_item_file(&items[index]));
    stray_items.extend(extra_items.iter().map(|&index| &items[index]));
    if let Some(&first) = extra_files.first() {
        let n = count(extra_files.len());
        issues.add_count(
            IssueSeverity::Info,
            IssueCode::ExtraFiles,
            &items[first].display,
            n,
        );
    }
    // Item files outside the mod folders belong to the archive's only mod (PLAN §15).
    let only_candidate = plan.candidates.len() == 1;
    if !only_candidate && let Some(first) = stray_items.first() {
        issues.add_count(
            IssueSeverity::Info,
            IssueCode::ItemFilesUnassigned,
            &first.display,
            count(stray_items.len()),
        );
    }
    let stray: Vec<FileItem> = if only_candidate {
        stray_items.into_iter().cloned().collect()
    } else {
        Vec::new()
    };
    let root_paths: Vec<(RootKind, Option<PathBuf>)> = inspection
        .roots
        .iter()
        .map(|&kind| (kind, root_path(input.content, input.scan_input, kind)))
        .collect();
    let root_names: Vec<(RootKind, String)> = root_paths
        .iter()
        .map(|(kind, path)| {
            let name = path.as_ref().and_then(|path| path.file_name()).map_or_else(
                || kind.folder().to_owned(),
                |name| name.to_string_lossy().into_owned(),
            );
            (*kind, name)
        })
        .collect();
    let candidate_input = CandidateInput {
        items: &items,
        source_paths: &source_paths,
        root_names: &root_names,
        game_view_len: input.scan_input.game_view_len,
        names: &input.options.names,
        content: input.content,
        item_ctx: input.items,
        stray_items: &stray,
    };
    let (candidates, stored_candidates) = build_candidates(&candidate_input, &plan, issues);
    inspection.groups = plan
        .groups
        .iter()
        .map(|group| VariantGroup {
            id: group.id,
            candidates: group.candidates.clone(),
        })
        .collect();
    inspection.available_bytes = input.available_override.or_else(|| {
        root_paths
            .iter()
            .filter_map(|(_, path)| {
                available_space(path.as_deref().unwrap_or(&input.scan_input.paks))
            })
            .min()
    });
    check_space(&candidates, inspection.available_bytes, issues);
    inspection.candidates = candidates;
    stored.candidates = stored_candidates;
}

fn is_item_file(item: &FileItem) -> bool {
    item.path
        .last()
        .is_some_and(|name| is_item_file_name(std::ffi::OsStr::new(name)))
}

/// A file path that is also (fold-equal) a folder prefix of another file.
fn check_file_folder_overlap(items: &[FileItem], issues: &mut Issues) {
    let folders: HashSet<String> = items
        .iter()
        .flat_map(|item| (1..item.path.len()).map(|depth| folded_path(&item.path[..depth])))
        .collect();
    for item in items {
        if folders.contains(&folded_path(&item.path)) {
            issues.block(IssueCode::DuplicateDiffers, &item.display);
        }
    }
}

fn check_space(candidates: &[Candidate], available: Option<u64>, issues: &mut Issues) {
    let bytes: u64 = candidates
        .iter()
        .filter(|candidate| candidate.selected)
        .map(|candidate| candidate.bytes)
        .sum();
    if available.is_some_and(|available| available < needs_space(bytes)) {
        issues.warn(IssueCode::NoSpace, "");
    }
}

pub(crate) fn root_path(
    content: &ScanContent,
    input: &ScanInput,
    kind: RootKind,
) -> Option<PathBuf> {
    super::existing::root_folder(content, input, kind)
}

pub(crate) fn available_space(path: &Path) -> Option<u64> {
    platform::fs_path(path).and_then(fs4::available_space).ok()
}
