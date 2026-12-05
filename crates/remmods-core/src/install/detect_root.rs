//! Which mod roots an archive's files belong to (spec §5.3 step 6, amended 2026-12-05: one part
//! per root, PLAN §15). Pure and independent of the order of its input.

use super::model::{IssueCode, RootReason};
use super::plan::path_order;
use crate::mods::RootKind;

const LIVE_PAYLOAD: [&str; 4] = ["pak", "ucas", "utoc", "sig"];
const OFF_PAYLOAD: [&str; 4] = ["pak-x", "ucas-x", "utoc-x", "sig-x"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RootDetection {
    /// The first of `roots`.
    pub kind: RootKind,
    pub reason: RootReason,
    /// The roots the payload goes to, in `RootKind` order. More than one makes one part per root.
    pub roots: Vec<RootKind>,
    /// Per input file: its root and its path below the root segment, or `None` when it lies
    /// outside every root (`OutsideRoot`). Without segments every path is kept as it is.
    pub placed: Vec<Option<(RootKind, Vec<String>)>>,
    /// Files dropped as outside the roots.
    pub outside_root: u32,
    /// `MixedRoots`, `ScriptMod`, `NoPayload` (in that order).
    pub blocks: Vec<IssueCode>,
    /// With `MixedRoots`: the input index of the first payload file (by path) without a root
    /// segment.
    pub unrooted: Option<usize>,
}

/// `.pak/.ucas/.utoc/.sig` and their `-x` forms, ASCII-case-insensitive.
pub(crate) fn is_payload_name(name: &str) -> bool {
    is_live_payload_name(name) || is_off_payload_name(name)
}

pub(crate) fn is_live_payload_name(name: &str) -> bool {
    has_extension(name, &LIVE_PAYLOAD)
}

pub(crate) fn is_off_payload_name(name: &str) -> bool {
    has_extension(name, &OFF_PAYLOAD)
}

fn has_extension(name: &str, extensions: &[&str]) -> bool {
    name.rsplit_once('.').is_some_and(|(stem, extension)| {
        !stem.is_empty()
            && extensions
                .iter()
                .any(|wanted| extension.eq_ignore_ascii_case(wanted))
    })
}

fn root_segment(name: &str) -> Option<RootKind> {
    RootKind::ALL
        .into_iter()
        .find(|kind| kind.folder().eq_ignore_ascii_case(name))
}

/// The first folder component naming a root, with its position.
fn first_segment(path: &[String]) -> Option<(usize, RootKind)> {
    folder_of(path)
        .iter()
        .enumerate()
        .find_map(|(index, part)| root_segment(part).map(|kind| (index, kind)))
}

fn file_name(path: &[String]) -> &str {
    path.last().map_or("", String::as_str)
}

pub fn detect_root(files: &[Vec<String>]) -> RootDetection {
    let payload: Vec<usize> = (0..files.len())
        .filter(|&index| is_payload_name(file_name(&files[index])))
        .collect();
    let mut roots: Vec<RootKind> = payload
        .iter()
        .filter_map(|&index| first_segment(&files[index]).map(|(_, kind)| kind))
        .collect();
    roots.sort();
    roots.dedup();
    let mut blocks = Vec::new();
    let detection = if roots.is_empty() {
        without_segment(files, &mut blocks)
    } else {
        by_segment(files, &payload, roots, &mut blocks)
    };
    if payload.is_empty() {
        blocks.push(IssueCode::NoPayload);
    }
    RootDetection {
        blocks,
        ..detection
    }
}

/// Each file goes to the root its own first segment names, when the payload uses that root.
/// Payload without a segment next to payload with one has no root to go to: `MixedRoots`.
fn by_segment(
    files: &[Vec<String>],
    payload: &[usize],
    roots: Vec<RootKind>,
    blocks: &mut Vec<IssueCode>,
) -> RootDetection {
    let unrooted = payload
        .iter()
        .copied()
        .filter(|&index| first_segment(&files[index]).is_none())
        .min_by_key(|&index| path_order(&files[index]));
    if unrooted.is_some() {
        blocks.push(IssueCode::MixedRoots);
    }
    let mut outside_root = 0;
    let placed = files
        .iter()
        .map(|path| match first_segment(path) {
            Some((index, kind)) if roots.contains(&kind) => {
                Some((kind, path[index + 1..].to_vec()))
            }
            _ => {
                outside_root += 1;
                None
            }
        })
        .collect();
    RootDetection {
        kind: roots.first().copied().unwrap_or(RootKind::Standard),
        reason: RootReason::PathSegment,
        roots,
        placed,
        outside_root,
        blocks: Vec::new(),
        unrooted,
    }
}

fn without_segment(files: &[Vec<String>], blocks: &mut Vec<IssueCode>) -> RootDetection {
    let payload_folders: Vec<&[String]> = files
        .iter()
        .filter(|path| is_payload_name(file_name(path)))
        .map(|path| folder_of(path))
        .collect();
    let config_lua = files.iter().any(|path| {
        file_name(path).eq_ignore_ascii_case("config.lua")
            && payload_folders.contains(&folder_of(path))
    });
    let script = files.iter().any(|path| {
        let name = file_name(path);
        has_extension(name, &["lua"]) || has_extension(name, &["dll"])
    });
    let (kind, reason) = if config_lua {
        (RootKind::Logic, RootReason::ConfigLua)
    } else {
        if script {
            blocks.push(IssueCode::ScriptMod);
        }
        (RootKind::Standard, RootReason::Default)
    };
    RootDetection {
        kind,
        reason,
        roots: vec![kind],
        placed: files
            .iter()
            .map(|path| Some((kind, path.clone())))
            .collect(),
        outside_root: 0,
        blocks: Vec::new(),
        unrooted: None,
    }
}

fn folder_of(path: &[String]) -> &[String] {
    path.split_last().map_or(&[][..], |(_, folders)| folders)
}
