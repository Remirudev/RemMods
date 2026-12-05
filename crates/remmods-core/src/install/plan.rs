//! Wrappers, candidates and variant groups (spec §5.3 step 7; one part per root since 2026-12-05,
//! PLAN §15). Pure and independent of the order of its input.

use std::collections::{BTreeMap, BTreeSet};

use super::detect_root::is_payload_name;
use crate::mods::RootKind;
use crate::safe_fs::names::{fold_key, order_key};

type OrderKey = (String, Vec<u8>);
/// An input index with the path below the candidate folder.
type Member = (usize, Vec<String>);

/// One file below its root.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanFile {
    pub root: RootKind,
    pub path: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlannedCandidate {
    /// Index across the parts: roots in `RootKind` order, then `order_key` order of `inner`.
    pub id: u32,
    /// The root this candidate installs into.
    pub root: RootKind,
    pub name: String,
    /// Components (below the root) before the candidate's own files.
    pub inner: Vec<String>,
    /// Input indices with the path below the candidate folder, in `order_key` order of the path.
    pub files: Vec<(usize, Vec<String>)>,
    pub group: Option<u32>,
    pub selected: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlannedGroup {
    pub id: u32,
    pub candidates: Vec<u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CandidatePlan {
    pub candidates: Vec<PlannedCandidate>,
    pub groups: Vec<PlannedGroup>,
    /// Top-level items outside the chosen candidate folders (not installed), root by root.
    pub extra_files: Vec<usize>,
}

/// Each root's files are planned on their own; folders that ship the same payload names are
/// alternatives across the whole archive.
pub fn plan_candidates(files: &[PlanFile], source_stem: &str) -> CandidatePlan {
    let mut plan = CandidatePlan::default();
    for root in RootKind::ALL {
        let part: Vec<usize> = (0..files.len())
            .filter(|&index| files[index].root == root)
            .collect();
        if !part.is_empty() {
            plan_part(files, &part, root, source_stem, &mut plan);
        }
    }
    plan.groups = variant_groups(&mut plan.candidates);
    plan
}

/// One root's candidates and extra files, appended to `plan` (ids continue from its length).
fn plan_part(
    files: &[PlanFile],
    part: &[usize],
    root: RootKind,
    source_stem: &str,
    plan: &mut CandidatePlan,
) {
    let path = |index: usize| files[index].path.as_slice();
    let (depth, wrapper) = wrapper_depth(part.iter().map(|&index| path(index)));
    let first_id = plan.candidates.len();
    let top_level_payload = part
        .iter()
        .any(|&index| path(index).len() == depth + 1 && is_payload_name(last(path(index))));
    if top_level_payload {
        let inner = part
            .first()
            .map(|&index| path(index)[..depth].to_vec())
            .unwrap_or_default();
        let name = wrapper.unwrap_or_else(|| source_stem.to_owned());
        let members = part
            .iter()
            .map(|&index| (index, path(index)[depth..].to_vec()))
            .collect();
        plan.candidates
            .push(candidate(first_id, root, name, inner, members));
        return;
    }
    let folders: BTreeSet<OrderKey> = part
        .iter()
        .map(|&index| path(index))
        .filter(|path| path.len() > depth + 1 && is_payload_name(last(path)))
        .map(|path| order_key(&path[depth]))
        .collect();
    let mut by_folder: BTreeMap<OrderKey, Vec<Member>> = BTreeMap::new();
    let mut extra_files = Vec::new();
    for &index in part {
        let file = path(index);
        let key = file.get(depth).map(|component| order_key(component));
        match key.filter(|key| folders.contains(key) && file.len() > depth + 1) {
            Some(key) => by_folder
                .entry(key)
                .or_default()
                .push((index, file[depth + 1..].to_vec())),
            None => extra_files.push(index),
        }
    }
    for (position, members) in by_folder.into_values().enumerate() {
        let first = path(members[0].0);
        let name = first[depth].clone();
        let inner = first[..=depth].to_vec();
        plan.candidates
            .push(candidate(first_id + position, root, name, inner, members));
    }
    extra_files.sort_by_key(|&index| path_order(path(index)));
    plan.extra_files.extend(extra_files);
}

/// Strips the common first component while every file has at least two more and all agree.
fn wrapper_depth<'a>(paths: impl Iterator<Item = &'a [String]> + Clone) -> (usize, Option<String>) {
    let mut depth = 0;
    let mut wrapper = None;
    loop {
        let Some(first) = paths.clone().next().and_then(|path| path.get(depth)) else {
            return (depth, wrapper);
        };
        let shared = paths
            .clone()
            .all(|path| path.len() >= depth + 2 && path[depth] == *first);
        if !shared {
            return (depth, wrapper);
        }
        wrapper = Some(first.clone());
        depth += 1;
    }
}

fn candidate(
    id: usize,
    root: RootKind,
    name: String,
    inner: Vec<String>,
    mut files: Vec<(usize, Vec<String>)>,
) -> PlannedCandidate {
    files.sort_by_key(|(_, path)| path_order(path));
    PlannedCandidate {
        id: u32::try_from(id).unwrap_or(u32::MAX),
        root,
        name,
        inner,
        files,
        group: None,
        selected: true,
    }
}

/// Candidates whose payload basenames overlap (fold key) are alternatives: one group each, only
/// the first (by id) selected.
fn variant_groups(candidates: &mut [PlannedCandidate]) -> Vec<PlannedGroup> {
    let names: Vec<BTreeSet<String>> = candidates
        .iter()
        .map(|candidate| {
            candidate
                .files
                .iter()
                .map(|(_, path)| last(path))
                .filter(|name| is_payload_name(name))
                .map(fold_key)
                .collect()
        })
        .collect();
    let mut parent: Vec<usize> = (0..candidates.len()).collect();
    for left in 0..candidates.len() {
        for right in left + 1..candidates.len() {
            if !names[left].is_disjoint(&names[right]) {
                let (a, b) = (find(&mut parent, left), find(&mut parent, right));
                parent[a.max(b)] = a.min(b);
            }
        }
    }
    let mut members: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for index in 0..candidates.len() {
        let root = find(&mut parent, index);
        members.entry(root).or_default().push(index);
    }
    let mut groups = Vec::new();
    for list in members.into_values().filter(|list| list.len() > 1) {
        let id = u32::try_from(groups.len()).unwrap_or(u32::MAX);
        for (position, &index) in list.iter().enumerate() {
            candidates[index].group = Some(id);
            candidates[index].selected = position == 0;
        }
        groups.push(PlannedGroup {
            id,
            candidates: list.iter().map(|&index| candidates[index].id).collect(),
        });
    }
    groups
}

fn find(parent: &mut [usize], index: usize) -> usize {
    let mut current = index;
    while parent[current] != current {
        current = parent[current];
    }
    current
}

fn last(path: &[String]) -> &str {
    path.last().map_or("", String::as_str)
}

pub(crate) fn path_order(path: &[String]) -> Vec<(String, Vec<u8>)> {
    path.iter().map(|part| order_key(part)).collect()
}
