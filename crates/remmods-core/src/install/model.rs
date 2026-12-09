//! Install types (spec §5.2): what the preview shows and what a start asks for.

use std::path::PathBuf;

use crate::archive::{ArchiveFormat, NameEncoding};
use crate::mods::{ModRef, RootKind};
use crate::safe_fs::names::NameIssue;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InstallSource {
    Path(PathBuf),
    ArchiveRow { mod_ref: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceKind {
    Zip,
    SevenZip,
    Rar,
    Folder,
    /// Never installed: a picture for a mod's details.
    Image,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceReject {
    UnsupportedType,
    Missing,
    Link,
    InsidePaks,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NameOverride {
    pub id: u32,
    pub name: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InspectOptions {
    pub encoding: NameEncoding,
    pub root: Option<RootKind>,
    pub names: Vec<NameOverride>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RootReason {
    PathSegment,
    ConfigLua,
    Default,
    Chosen,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IssueSeverity {
    Block,
    Warn,
    Info,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IssueCode {
    UnsafePath,
    Link,
    Special,
    AntiItem,
    DuplicateIdentical,
    DuplicateDiffers,
    DuplicateRaw,
    CaseClash,
    InvalidName,
    NotPortable,
    Undecodable,
    LegacyNames,
    NestedArchive,
    ShipsDisabled,
    ShipsBothStates,
    ScriptMod,
    NoPayload,
    MixedRoots,
    OutsideRoot,
    ExtraFiles,
    PathTooLong,
    AlsoInRoot,
    Ambiguous,
    Replaces,
    NoSpace,
    EmptyDirs,
    /// No item folder (no TKData Mod Loader): the item files are not installed.
    ItemFolderMissing,
    /// A same-name file RemMods did not install is in the item folder.
    ItemFileForeign,
    /// Another mod owns an item file of that name.
    ItemFileOwned,
    /// Item files outside the mod folders of an archive with several mods: not installed.
    ItemFilesUnassigned,
    /// Two item files with one name (case ignored).
    ItemFileDuplicate,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstallIssue {
    pub severity: IssueSeverity,
    pub code: IssueCode,
    pub path: String,
    pub count: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExistingRelation {
    SameName,
    FoldEqual,
    DisabledPrefix,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExistingMatch {
    pub mod_ref: ModRef,
    pub key: String,
    pub rel: String,
    pub relation: ExistingRelation,
    pub ambiguous: bool,
}

/// What one of a candidate's item files meets in the loader's item folder (PLAN §15).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemFileState {
    New,
    /// The mod this candidate replaces owns it; the two swap.
    Replaces,
    /// A same-name file RemMods did not install; it goes to the Trash only with Replace items.
    Foreign,
    /// Another mod owns that name: the install is blocked.
    Owned,
    /// No item folder: not installed.
    NoFolder,
}

/// One of the loader's item files (`.tkmod`) a candidate ships.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ItemFile {
    pub name: String,
    pub state: ItemFileState,
    /// The owning mod's key when `Owned`.
    pub owner: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    /// Stable for the same source + encoding + root.
    pub id: u32,
    /// The root this candidate installs into (one part per root, PLAN §15).
    pub root: RootKind,
    /// Proposed (or overridden) folder name.
    pub name: String,
    /// `/`-joined path inside the source, "" = top level.
    pub inner: String,
    pub files: u32,
    pub payload: u32,
    pub shipped_off: u32,
    pub bytes: u64,
    pub group: Option<u32>,
    pub selected: bool,
    pub name_issue: Option<NameIssue>,
    pub fixed_name: Option<String>,
    pub existing: Option<ExistingMatch>,
    pub also_in: Vec<RootKind>,
    pub path_too_long: bool,
    /// The item files this candidate installs into the loader's item folder.
    pub item_files: Vec<ItemFile>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VariantGroup {
    pub id: u32,
    pub candidates: Vec<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CaseClash {
    pub id: u32,
    pub paths: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Inspection {
    /// "insp-" + 32 hex.
    pub id: String,
    /// Display name of the archive file or folder.
    pub source_name: String,
    pub format: ArchiveFormat,
    pub encoding: NameEncoding,
    pub legacy_names: bool,
    pub entries: u32,
    pub files: u32,
    pub total_bytes: u64,
    pub detected_root: RootKind,
    pub root_reason: RootReason,
    /// The first of `roots`.
    pub root: RootKind,
    /// Every root the candidates install into, in `RootKind` order; more than one only when the
    /// archive names several (no chosen root then).
    pub roots: Vec<RootKind>,
    pub candidates: Vec<Candidate>,
    pub groups: Vec<VariantGroup>,
    pub clashes: Vec<CaseClash>,
    pub issues: Vec<InstallIssue>,
    /// Any Block issue.
    pub blocked: bool,
    pub available_bytes: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CandidatePick {
    pub id: u32,
    pub replace: bool,
    /// Same-name item files RemMods did not install go to the Trash (PLAN §15).
    pub replace_items: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClashPick {
    pub id: u32,
    pub keep: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartRequest {
    pub inspection: String,
    pub picks: Vec<CandidatePick>,
    pub clashes: Vec<ClashPick>,
    pub auto_fix: bool,
    pub apply_while_running: bool,
    /// Written into each installed mod's `modinfo.json` after the commit (PLAN §15); blank =
    /// none, and nothing is written.
    pub author: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InstallPhase {
    Preparing,
    Extracting,
    Committing,
    CleaningUp,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstallProgress {
    pub phase: InstallPhase,
    pub done_bytes: u64,
    pub total_bytes: u64,
    pub done_files: u32,
    pub total_files: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeptReason {
    TrashUnavailable,
    TrashFailed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReplacedOld {
    Trashed,
    KeptInRepair { reason: KeptReason },
}

/// The author asked for at install time, per installed mod.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuthorOutcome {
    Saved,
    /// The mod is installed; only its `modinfo.json` could not be written.
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstalledMod {
    pub key: String,
    pub mod_ref: Option<ModRef>,
    pub rel: String,
    pub files: u32,
    pub replaced: Option<ReplacedOld>,
    /// `None` when no author was given.
    pub author: Option<AuthorOutcome>,
    /// Item files installed with the mod.
    pub items: u32,
}

#[derive(Clone, Debug)]
pub struct InstallOutcome {
    pub refreshed: crate::mods::Refreshed,
    pub installed: Vec<InstalledMod>,
}
