//! `install_start` (spec §5.4): validate, guard A (targets, space, roots, staging), extraction
//! without the lock, guard B (re-checks, one commit batch, meta, Trash); any error or cancel
//! before the commit discards the staging folders under a fresh guard on the job's scope. The
//! picks may go to several roots (one part per root, PLAN §15): each stages inside its own root,
//! and one batch commits them all.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use super::api::{check_fingerprint, open_source};
use super::author::requested_author;
use super::commit::{PickOps, pick_ops, trash_aside};
use super::error::{InstallBlock, InstallError, blocked};
use super::existing::find_existing;
use super::inspect::{available_space, needs_space};
use super::issues::count;
use super::items::{ItemContext, pick_items};
use super::job::{Job, Pick, PickRoots, check_targets, validate};
use super::model::{InstallOutcome, InstallPhase, InstallProgress, InstalledMod, StartRequest};
use super::service::{InstallHooks, JobSlot, StoredInspection};
use super::stage::{InstallTarget, build_plan, run_extract};
use crate::archive::{ArchiveError, ExtractPlan, Limits};
use crate::mods::{ModRow, ModsError, ScanContent};
use crate::safe_fs::{RetryMode, WriteGuard};
use crate::{Core, CoreError};

const INSTALL_LABEL: &str = "install";

type Progress<'a> = &'a (dyn Fn(&InstallProgress) + Send + Sync);

/// Totals of the files a start stages.
#[derive(Clone, Copy)]
struct Totals {
    bytes: u64,
    files: u32,
}

impl Core {
    pub fn install_start(
        &self,
        request: &StartRequest,
        progress: Progress<'_>,
    ) -> Result<InstallOutcome, CoreError> {
        let stored = self
            .install
            .get(&request.inspection)
            .ok_or(InstallError::UnknownInspection)?;
        let (picks, dropped) = validate(&stored, request)?;
        let author = requested_author(&request.author)?;
        let slot = self.install.begin_job()?;
        if self.picks_move_items(&picks) && self.game_running_now() {
            return Err(ModsError::GameRunningItems.into());
        }
        let retry = self.running_retry(request.apply_while_running)?;
        check_fingerprint(&stored)?;
        let hooks = self.install.hooks();
        let (plan, inert) = {
            let stored_picks: Vec<_> = picks.iter().map(|pick| pick.stored).collect();
            build_plan(&stored_picks, &dropped)
        };
        let totals = Totals {
            bytes: plan.files.iter().map(|file| file.size).sum(),
            files: u32::try_from(plan.files.len()).unwrap_or(u32::MAX),
        };
        let mut job = self.prepare_job(&picks, &hooks, totals.bytes)?;
        report(progress, InstallPhase::Preparing, totals, 0, 0);
        let staged = self.stage(&stored, &job, &slot, &hooks, progress, (&plan, inert));
        let result = staged.and_then(|inert| {
            report(
                progress,
                InstallPhase::Committing,
                totals,
                totals.bytes,
                totals.files,
            );
            self.commit(&stored, &picks, &mut job, &inert, retry, author)
        });
        match result {
            Ok(outcome) => Ok(outcome),
            Err(error) => {
                report(progress, InstallPhase::CleaningUp, totals, 0, 0);
                self.clean_up(job);
                if let Err(refresh_error) = self.mods_refresh() {
                    log::warn!("refresh after a failed install failed: {refresh_error}");
                }
                Err(error)
            }
        }
    }

    /// Guard A: fresh scan, target re-check, space in every root, the root folders (all created
    /// before the first staging folder), then one staging folder per pick inside its own root.
    fn prepare_job(
        &self,
        picks: &[Pick<'_>],
        hooks: &InstallHooks,
        bytes: u64,
    ) -> Result<Job, CoreError> {
        let input = self.mods_scan_input()?;
        let mut guard = self.ops.write(self.manage_scope(&input)?)?;
        self.check_marker(&input)?;
        let fresh = self.mods.refresh(&input)?;
        let roots = PickRoots::resolve(&fresh.snapshot.content, &input, picks);
        check_targets(&fresh.snapshot.content, &roots, picks)?;
        let needed = needs_space(bytes);
        for (_, root) in roots.entries() {
            let space_at = root.as_deref().unwrap_or(&input.paks);
            let available = hooks.available_space.or_else(|| available_space(space_at));
            if let Some(available) = available
                && available < needed
            {
                return Err(InstallError::NoSpace { needed, available }.into());
            }
        }
        let mut folders = Vec::with_capacity(roots.entries().len());
        for (kind, root) in roots.entries() {
            let folder = match root {
                Some(root) => root.clone(),
                None => guard.create_mod_root(kind.folder())?,
            };
            folders.push((*kind, folder));
        }
        let pick_roots = picks
            .iter()
            .map(|pick| {
                folders
                    .iter()
                    .find(|(kind, _)| *kind == pick.root())
                    .map(|(_, folder)| folder.clone())
                    .ok_or_else(|| blocked(InstallBlock::TargetChanged))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let mut staging = Vec::with_capacity(picks.len());
        for root in &pick_roots {
            let suffix = uuid::Uuid::new_v4().simple().to_string();
            match guard.create_staging(root, &suffix) {
                Ok(dir) => staging.push(dir),
                Err(error) => {
                    for dir in staging {
                        if let Err(discard) = guard.discard_staging(dir) {
                            log::warn!("discarding a staging folder failed: {discard}");
                        }
                    }
                    return Err(error.into());
                }
            }
        }
        Ok(Job {
            scope: guard.scope().clone(),
            paks: input.paks,
            roots: pick_roots,
            staging,
        })
    }

    /// Extraction without the lock; then the source must be unchanged and the job not
    /// cancelled. Returns the inert files per pick.
    fn stage(
        &self,
        stored: &StoredInspection,
        job: &Job,
        slot: &JobSlot<'_>,
        hooks: &InstallHooks,
        progress: Progress<'_>,
        (plan, inert): (&ExtractPlan, HashSet<u32>),
    ) -> Result<Vec<Vec<PathBuf>>, CoreError> {
        let reader = open_source(&stored.source, stored.folder, &Limits::default())?;
        if reader.listing().entries.len() != stored.entry_count {
            return Err(InstallError::SourceChanged.into());
        }
        let mut target = InstallTarget::new(&job.staging, inert, hooks.panic_in_target);
        match run_extract(reader, plan, &mut target, &slot.cancel, progress) {
            Ok(_) => {}
            Err(ArchiveError::Cancelled) => return Err(InstallError::Cancelled.into()),
            Err(error) => return Err(InstallError::Archive(error).into()),
        }
        check_fingerprint(stored)?;
        if let Some(after_stage) = &hooks.after_stage {
            let folders: Vec<PathBuf> = job
                .staging
                .iter()
                .map(|dir| dir.path().to_path_buf())
                .collect();
            after_stage(&folders);
        }
        if slot.cancel.is_cancelled() {
            return Err(InstallError::Cancelled.into());
        }
        Ok(target.inert)
    }

    /// Guard B: the same Paks, fresh re-checks, one all-or-none batch, then meta, Trash and the
    /// author.
    fn commit(
        &self,
        stored: &StoredInspection,
        picks: &[Pick<'_>],
        job: &mut Job,
        inert: &[Vec<PathBuf>],
        retry: RetryMode,
        author: Option<&str>,
    ) -> Result<InstallOutcome, CoreError> {
        let input = self.mods_scan_input()?;
        if input.paks != job.paks {
            return Err(blocked(InstallBlock::TargetChanged).into());
        }
        let guard = self.ops.write(self.manage_scope(&input)?)?;
        self.check_marker(&input)?;
        let fresh = self.mods.refresh(&input)?;
        let content = &fresh.snapshot.content;
        let roots = PickRoots::resolve(content, &input, picks);
        let moved = picks
            .iter()
            .zip(&job.roots)
            .any(|(pick, root)| roots.get(pick.root()) != Some(root.as_path()));
        if moved {
            return Err(blocked(InstallBlock::TargetChanged).into());
        }
        check_targets(content, &roots, picks)?;
        let meta = self.mods.meta().load();
        let item_dir = guard.scope().item_dir().map(Path::to_path_buf);
        let items = ItemContext::read(item_dir, &meta.meta, content);
        let mut ops = Vec::new();
        let mut item_ops = Vec::new();
        let mut item_trash = Vec::new();
        let mut asides = Vec::new();
        for (((pick, staging), inert), root) in
            picks.iter().zip(&job.staging).zip(inert).zip(&job.roots)
        {
            guard.record_inert(staging, inert)?;
            let old = existing_row(content, pick);
            let target = root.join(pick.final_name());
            let PickOps {
                ops: pick_ops,
                aside,
            } = pick_ops(staging, inert, &target, old.map(|row| (row, &input)))?;
            ops.extend(pick_ops);
            let part = pick_items(
                &items,
                &pick.stored.items,
                old.zip(aside.as_deref()),
                &target,
                pick.candidate.payload > 0,
                pick.replace_items,
            )?;
            item_ops.extend(part.ops);
            item_trash.extend(part.trash);
            asides.push(aside.zip(old.map(|row| row.key.clone())));
        }
        if !(item_ops.is_empty() && item_trash.is_empty()) && self.game_running_now() {
            return Err(ModsError::GameRunningItems.into());
        }
        // Item moves run after every folder op: their mod side lies below a renamed folder.
        ops.extend(item_ops);
        if !item_trash.is_empty() {
            guard.trash_item_files(&self.trash_env, &item_trash, chrono::Local::now())?;
        }
        guard.rename_batch_replacing(&ops, &self.batch_options(INSTALL_LABEL, retry))?;
        for dir in std::mem::take(&mut job.staging) {
            if let Err(error) = guard.finish_staging(dir) {
                log::warn!("dropping a staging entry after the commit failed: {error}");
            }
        }
        let mut installed = self.after_commit(&guard, stored, picks, &asides, &job.roots);
        let mut refreshed = self.final_refresh(&input)?;
        if let Some(author) = author {
            refreshed =
                self.save_install_author(&guard, &input, author, &mut installed, refreshed)?;
        }
        let installed = installed
            .into_iter()
            .map(|mut item| {
                item.mod_ref = refreshed
                    .snapshot
                    .content
                    .rows
                    .iter()
                    .find(|row| row.key == item.key)
                    .map(|row| row.mod_ref.clone());
                item
            })
            .collect();
        Ok(InstallOutcome {
            refreshed,
            installed,
        })
    }

    /// mod-meta.json (added, source, no disable record) and the Trash for replaced mods. Errors
    /// here are logged: the install itself is done.
    fn after_commit(
        &self,
        guard: &WriteGuard<'_>,
        stored: &StoredInspection,
        picks: &[Pick<'_>],
        asides: &[Option<(PathBuf, String)>],
        roots: &[PathBuf],
    ) -> Vec<InstalledMod> {
        let now = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        let keys: Vec<String> = picks
            .iter()
            .map(|pick| format!("{}:{}", pick.root().key_prefix(), pick.final_name()))
            .collect();
        let source = stored.inspection.source_name.clone();
        let meta = self.mods.meta().update(guard, |meta| {
            for ((key, aside), pick) in keys.iter().zip(asides).zip(picks) {
                if let Some((_, old_key)) = aside
                    && old_key != key
                {
                    meta.remove(old_key);
                }
                let entry = meta.mods.entry(key.clone()).or_default();
                entry.added = Some(now.clone());
                entry.source = Some(source.clone());
                entry.disabled = None;
                entry.tkmods.clone_from(&pick.stored.items);
            }
        });
        if let Err(error) = meta {
            log::warn!("writing mod-meta.json after an install failed: {error}");
        }
        picks
            .iter()
            .zip(keys)
            .zip(asides)
            .zip(roots)
            .map(|(((pick, key), aside), root)| InstalledMod {
                key,
                mod_ref: None,
                rel: format!("{}/{}", folder_name(root, pick), pick.final_name()),
                files: pick.candidate.files,
                replaced: aside
                    .as_ref()
                    .map(|(folder, _)| trash_aside(guard, &self.trash_env, folder)),
                author: None,
                items: count(pick.stored.items.len()),
            })
            .collect()
    }

    /// Item files go out with a new mod or come home with a replaced one.
    fn picks_move_items(&self, picks: &[Pick<'_>]) -> bool {
        let meta = self.mods.meta().load();
        picks.iter().any(|pick| {
            !pick.stored.items.is_empty()
                || pick
                    .candidate
                    .existing
                    .as_ref()
                    .is_some_and(|existing| !meta.meta.item_files(&existing.key).is_empty())
        })
    }

    /// Discards what is left of the staging folders under a fresh guard on the job's own scope
    /// (the game folder may have changed meanwhile). Failures are logged; the folders stay inert.
    fn clean_up(&self, job: Job) {
        if job.staging.is_empty() {
            return;
        }
        match self.ops.write(job.scope.clone()) {
            Ok(guard) => {
                for dir in job.staging {
                    if let Err(error) = guard.discard_staging(dir) {
                        log::warn!("discarding a staging folder failed: {error}");
                    }
                }
            }
            Err(error) => log::warn!("no guard to discard the staging folders: {error}"),
        }
    }
}

/// The root folder's on-disk name, or the name it was created with.
fn folder_name(root: &Path, pick: &Pick<'_>) -> String {
    root.file_name().map_or_else(
        || pick.root().folder().to_owned(),
        |name| name.to_string_lossy().into_owned(),
    )
}

fn existing_row<'a>(content: &'a ScanContent, pick: &Pick<'_>) -> Option<&'a ModRow> {
    let (existing, _) = find_existing(content, pick.root(), pick.final_name());
    let existing = existing?;
    content
        .rows
        .iter()
        .find(|row| row.key == existing.key && row.mod_ref == existing.mod_ref)
}

fn report(progress: Progress<'_>, phase: InstallPhase, totals: Totals, bytes: u64, files: u32) {
    progress(&InstallProgress {
        phase,
        done_bytes: bytes,
        total_bytes: totals.bytes,
        done_files: files,
        total_files: totals.files,
    });
}
