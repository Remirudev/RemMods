//! The author asked for when a mod is dropped (PLAN §15, 2026-12-09): written into each installed
//! mod's `modinfo.json` after the commit, next to the fields the archive shipped. The install is
//! done by then, so a write that fails is reported per mod, never as a failed install.

use super::model::{AuthorOutcome, InstalledMod};
use crate::mods::{
    MODINFO_FIELD_MAX_CHARS, ModTarget, ModsError, Refreshed, ScanInput, save_modinfo, with_author,
};
use crate::safe_fs::WriteGuard;
use crate::{Core, CoreError};

/// The author to write, trimmed; `None` when blank. Checked before anything is written.
pub(crate) fn requested_author(author: &str) -> Result<Option<&str>, ModsError> {
    let author = author.trim();
    if author.chars().count() > MODINFO_FIELD_MAX_CHARS {
        return Err(ModsError::FieldTooLong { field: "author" });
    }
    Ok((!author.is_empty()).then_some(author))
}

impl Core {
    /// Writes `author` for every installed mod that is a row of `refreshed` (a folder that turned
    /// out to be an author folder is none), then rescans when something was written.
    pub(super) fn save_install_author(
        &self,
        guard: &WriteGuard<'_>,
        input: &ScanInput,
        author: &str,
        installed: &mut [InstalledMod],
        refreshed: Refreshed,
    ) -> Result<Refreshed, CoreError> {
        let content = &refreshed.snapshot.content;
        let mut written = false;
        for item in installed.iter_mut() {
            let result = match content.rows.iter().find(|row| row.key == item.key) {
                Some(row) => {
                    let target = ModTarget {
                        mod_ref: row.mod_ref.clone(),
                        key: row.key.clone(),
                    };
                    save_modinfo(
                        guard,
                        input,
                        content,
                        &target,
                        &with_author(&row.info, author),
                    )
                }
                None => Err(ModsError::Stale.into()),
            };
            item.author = Some(match result {
                Ok(()) => {
                    written = true;
                    AuthorOutcome::Saved
                }
                Err(error) => {
                    log::warn!("saving the author of {} failed: {error}", item.key);
                    AuthorOutcome::Failed
                }
            });
        }
        if !written {
            return Ok(refreshed);
        }
        Ok(self.final_refresh(input)?)
    }
}
