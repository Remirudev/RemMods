//! Archives for several mod folders (PLAN §15, 2026-12-05; SPEC-P4 amendment M1): one part per
//! root, each staged inside its own root, one all-or-none commit for all of them.
#![allow(clippy::expect_used, clippy::disallowed_methods)]

mod archive_support;
mod install_support;
mod mods_support;
mod support;

use install_support::{
    InstallFixture, State, default_request, fixture, has_issue, install_error, journal_entries,
};
use remmods_core::install::{
    InspectOptions, Inspection, InstallBlock, InstallError, IssueCode, IssueSeverity, KeptReason,
    NameOverride, ReplacedOld, RootReason,
};
use remmods_core::mods::{ModState, RootKind};
use remmods_core::platform;
use remmods_core::safe_fs::{FaultPlan, Scope};

const STAGE_ZIP: &str = "SM5_THE_MOON_Ver2.zip";
const MUSIC: &str = "SM5_THE_MOON_Ver2";
const PAKS: &str = "SM5_THE_MOON/Polaris/Content/Paks";

/// The layout of the stage mod that asked for parts: the stage in `Mods/STG`, its music loose in
/// `~mods`, videos and notes outside the mod folders.
fn stage_files() -> Vec<(String, &'static [u8])> {
    let movies = "SM5_THE_MOON/Polaris/Content/Movies/usm/StageSelect";
    vec![
        ("SM5_THE_MOON/Guide_English.txt".to_owned(), b"guide"),
        (
            format!("{movies}/Mov_UI_SS_Stage_04_Colosseum.usm"),
            b"movie",
        ),
        (
            format!("{movies}/Mov_UI_SS_Stage_Decide_04_Colosseum.usm"),
            b"decide",
        ),
        (format!("{PAKS}/~mods/The_Moon_Ost_P.pak"), b"music"),
        ("SM5_THE_MOON/Preview.png".to_owned(), b"png"),
        ("SM5_THE_MOON/가이드_한글.txt".to_owned(), b"guide ko"),
        (format!("{PAKS}/Mods/STG/SM5_CBP_P.pak"), b"stage pak"),
        (format!("{PAKS}/Mods/STG/SM5_CBP_P.ucas"), b"stage ucas"),
        (format!("{PAKS}/Mods/STG/SM5_CBP_P.utoc"), b"stage utoc"),
    ]
}

fn stage_zip(fixture: &InstallFixture) -> std::path::PathBuf {
    let files = stage_files();
    let refs: Vec<(&str, &[u8])> = files
        .iter()
        .map(|(name, data)| (name.as_str(), *data))
        .collect();
    fixture.zip(STAGE_ZIP, &refs)
}

fn named(names: &[(u32, &str)]) -> InspectOptions {
    InspectOptions {
        names: names
            .iter()
            .map(|(id, name)| NameOverride {
                id: *id,
                name: (*name).to_owned(),
            })
            .collect(),
        ..InspectOptions::default()
    }
}

fn parts(inspection: &Inspection) -> Vec<(u32, RootKind, &str, u32)> {
    inspection
        .candidates
        .iter()
        .map(|c| (c.id, c.root, c.name.as_str(), c.files))
        .collect()
}

/// `state()` without the empty roots a failed install may leave (they are created unjournaled,
/// like the original does).
fn state_without_new_roots(fixture: &InstallFixture, new_roots: &[&str]) -> State {
    let mut state = fixture.state();
    state
        .tree
        .retain(|line| new_roots.iter().all(|root| *line != format!("d {root}")));
    state
}

fn assert_no_staging(fixture: &InstallFixture) {
    for root in ["Mods", "~mods", "LogicMods"] {
        assert!(
            fixture.temp_folders(root).is_empty(),
            "temp folder left in {root}"
        );
    }
    assert!(journal_entries(&fixture.fx.paths.data_dir).is_empty());
}

#[test]
fn m1_stage_archive_installs_one_part_per_root() {
    let fixture = fixture(&[("Mods/Other/o.pak", b"o")]);
    let zip = stage_zip(&fixture);
    let inspection = fixture.inspect(&zip);
    assert!(!inspection.blocked, "{:?}", inspection.issues);
    assert_eq!(inspection.roots, vec![RootKind::Standard, RootKind::Legacy]);
    assert_eq!(
        (inspection.root, inspection.root_reason),
        (RootKind::Standard, RootReason::PathSegment)
    );
    assert_eq!(
        parts(&inspection),
        vec![
            (0, RootKind::Standard, "STG", 3),
            (1, RootKind::Legacy, MUSIC, 1),
        ]
    );
    let outside = inspection
        .issues
        .iter()
        .find(|issue| issue.code == IssueCode::OutsideRoot)
        .expect("outside-root note");
    assert_eq!((outside.severity, outside.count), (IssueSeverity::Info, 5));

    let renamed = fixture.inspect_with(&zip, &named(&[(0, "SM5_THE_MOON")]));
    assert_eq!(renamed.candidates[0].name, "SM5_THE_MOON");
    let outcome = fixture.start(&renamed).expect("install");

    assert_eq!(support::names_in(&fixture.fx.paks), vec!["Mods", "~mods"]);
    assert_eq!(
        fixture.read("Mods/SM5_THE_MOON/SM5_CBP_P.ucas"),
        b"stage ucas"
    );
    assert!(fixture.exists("Mods/SM5_THE_MOON/SM5_CBP_P.pak"));
    assert!(fixture.exists("Mods/SM5_THE_MOON/SM5_CBP_P.utoc"));
    assert_eq!(
        fixture.read(&format!("~mods/{MUSIC}/The_Moon_Ost_P.pak")),
        b"music"
    );
    let game = fixture.fx.paks.parent().expect("Content");
    assert!(!game.join("Movies").exists(), "nothing outside the roots");
    assert_eq!(
        fixture.fx.row("Standard:SM5_THE_MOON").state,
        ModState::Enabled
    );
    assert_eq!(
        fixture.fx.row(&format!("Legacy:{MUSIC}")).state,
        ModState::Enabled
    );
    let installed: Vec<(&str, &str)> = outcome
        .installed
        .iter()
        .map(|item| (item.key.as_str(), item.rel.as_str()))
        .collect();
    let music_key = format!("Legacy:{MUSIC}");
    let music_rel = format!("~mods/{MUSIC}");
    assert_eq!(
        installed,
        vec![
            ("Standard:SM5_THE_MOON", "Mods/SM5_THE_MOON"),
            (music_key.as_str(), music_rel.as_str()),
        ]
    );
    assert!(outcome.installed.iter().all(|item| item.mod_ref.is_some()));
    let meta = fixture.meta();
    for key in ["Standard:SM5_THE_MOON", music_key.as_str()] {
        assert_eq!(meta["mods"][key]["source"], STAGE_ZIP, "{key}");
    }
    assert_no_staging(&fixture);
}

#[test]
fn m1_chosen_root_is_ignored_for_several_roots() {
    let fixture = fixture(&[]);
    let zip = stage_zip(&fixture);
    let options = InspectOptions {
        root: Some(RootKind::Logic),
        ..InspectOptions::default()
    };
    let inspection = fixture.inspect_with(&zip, &options);
    assert_eq!(inspection.root_reason, RootReason::PathSegment);
    assert_eq!(inspection.roots, vec![RootKind::Standard, RootKind::Legacy]);
    assert_eq!(
        parts(&inspection),
        vec![
            (0, RootKind::Standard, "STG", 3),
            (1, RootKind::Legacy, MUSIC, 1),
        ]
    );
    let single = fixture.zip("Cool.zip", &[("~mods/Cool/x.pak", b"x")]);
    let moved = fixture.inspect_with(&single, &options);
    assert_eq!(
        (moved.root, moved.root_reason, moved.roots.clone()),
        (RootKind::Logic, RootReason::Chosen, vec![RootKind::Logic])
    );
    assert_eq!(moved.candidates[0].root, RootKind::Logic);
}

#[test]
fn m1_the_same_name_in_two_roots_is_fine() {
    let fixture = fixture(&[]);
    let zip = fixture.zip(
        "Mix.zip",
        &[
            ("Mods/A/a.pak", b"a"),
            ("LogicMods/B/b.pak", b"b"),
            ("LogicMods/B/config.lua", b"-- cfg"),
        ],
    );
    let inspection = fixture.inspect_with(&zip, &named(&[(0, "Moon"), (1, "moon")]));
    assert!(!inspection.blocked, "{:?}", inspection.issues);
    assert!(!has_issue(
        &inspection,
        IssueSeverity::Warn,
        IssueCode::InvalidName
    ));
    assert_eq!(
        parts(&inspection),
        vec![
            (0, RootKind::Standard, "Moon", 1),
            (1, RootKind::Logic, "moon", 2),
        ]
    );
    fixture.start(&inspection).expect("install");
    assert!(fixture.exists("Mods/Moon/a.pak"));
    assert!(fixture.exists("LogicMods/moon/b.pak"));
    assert!(fixture.exists("LogicMods/moon/config.lua"));
    assert_eq!(fixture.fx.row("Standard:Moon").state, ModState::Enabled);
    assert_eq!(fixture.fx.row("Logic:moon").state, ModState::Enabled);
    assert_no_staging(&fixture);
}

#[test]
fn m1_replace_matches_only_the_parts_own_root() {
    let fixture = fixture(&[
        ("Mods/STG/old.pak", b"old stage"),
        ("Mods/SM5_THE_MOON_Ver2/z.pak", b"other root"),
    ]);
    let zip = stage_zip(&fixture);
    let inspection = fixture.inspect(&zip);
    let stage = &inspection.candidates[0];
    let music = &inspection.candidates[1];
    assert_eq!(
        stage
            .existing
            .as_ref()
            .map(|existing| existing.rel.as_str()),
        Some("Mods/STG")
    );
    assert!(music.existing.is_none());
    assert_eq!(music.also_in, vec![RootKind::Standard]);
    let mut request = default_request(&inspection);
    request.picks[0].replace = false;
    let error = install_error(fixture.start_with(&request));
    assert!(matches!(
        error,
        InstallError::Blocked {
            reason: InstallBlock::ReplaceNotConfirmed
        }
    ));
    let outcome = fixture.start(&inspection).expect("install");
    // Tests never reach the Recycle Bin, so on Windows the old version stays as an inert Repair
    // leftover (as in D6).
    let windows = platform::os_kind() == platform::OsKind::Windows;
    let expected = if windows {
        ReplacedOld::KeptInRepair {
            reason: KeptReason::TrashUnavailable,
        }
    } else {
        ReplacedOld::Trashed
    };
    assert_eq!(outcome.installed[0].replaced, Some(expected));
    assert_eq!(outcome.installed[1].replaced, None);
    assert!(!fixture.exists("Mods/STG/old.pak"));
    assert_eq!(fixture.read("Mods/STG/SM5_CBP_P.pak"), b"stage pak");
    assert_eq!(fixture.read("Mods/SM5_THE_MOON_Ver2/z.pak"), b"other root");
    assert!(fixture.exists(&format!("~mods/{MUSIC}/The_Moon_Ost_P.pak")));
    if windows {
        assert!(fixture.temp_folders("~mods").is_empty());
        assert!(journal_entries(&fixture.fx.paths.data_dir).is_empty());
    } else {
        assert_no_staging(&fixture);
    }
}

/// Stage part: set-aside folder, old.pak → -x, staging → STG, three `-x` strips; music part:
/// staging → folder, one strip.
const COMMIT_OPS: usize = 8;

#[test]
fn m1_commit_failure_at_every_op_restores_both_roots() {
    let fixture = fixture(&[("Mods/STG/old.pak", b"old stage")]);
    let zip = stage_zip(&fixture);
    let inspection = fixture.inspect(&zip);
    let before = fixture.state();
    for k in 0..COMMIT_OPS {
        fixture.fx.core.inject_batch_fault(FaultPlan {
            fail_before: Some(k),
            ..FaultPlan::default()
        });
        assert!(fixture.start(&inspection).is_err(), "op {k}");
        assert_eq!(
            state_without_new_roots(&fixture, &["~mods"]),
            before,
            "op {k}"
        );
        assert_no_staging(&fixture);
    }
    fixture.fx.core.inject_batch_fault(FaultPlan {
        fail_before: Some(COMMIT_OPS),
        ..FaultPlan::default()
    });
    fixture.start(&inspection).expect("no op left to fail");
    assert!(fixture.exists("Mods/STG/SM5_CBP_P.pak"));
    assert!(fixture.exists(&format!("~mods/{MUSIC}/The_Moon_Ost_P.pak")));
}

fn scope_of(fixture: &InstallFixture) -> Scope {
    let app_dirs = [
        fixture.fx.paths.data_dir.as_path(),
        fixture.fx.paths.config_dir.as_path(),
    ];
    Scope::for_paks(&fixture.fx.paks, &app_dirs).expect("scope")
}

#[test]
fn m1_crash_during_the_commit_rolls_both_roots_back() {
    for k in 0..=COMMIT_OPS {
        let mut fixture = fixture(&[("Mods/STG/old.pak", b"old stage")]);
        let zip = stage_zip(&fixture);
        let inspection = fixture.inspect(&zip);
        let before = fixture.state();
        fixture.fx.core.inject_batch_fault(FaultPlan {
            crash_after: Some(k),
            ..FaultPlan::default()
        });
        assert!(fixture.start(&inspection).is_err(), "crash after {k}");
        let fresh = fixture.fx.second_core();
        drop(std::mem::replace(&mut fixture.fx.core, fresh));
        let report = {
            let guard = fixture
                .fx
                .core
                .ops
                .write(scope_of(&fixture))
                .expect("guard");
            guard.recovery().clone()
        };
        assert_eq!(report.discarded, 2, "crash after {k}: {report:?}");
        assert_eq!(report.stuck, 0, "crash after {k}: {report:?}");
        assert_eq!(
            state_without_new_roots(&fixture, &["~mods"]),
            before,
            "crash after {k}"
        );
        assert_no_staging(&fixture);
    }
}

/// Every root is created before the first staging folder: a root that cannot be created leaves
/// no staging behind in the roots that already exist.
#[test]
fn m1_a_root_that_cannot_be_made_stages_nothing() {
    let fixture = fixture(&[
        ("Mods/Other/o.pak", b"o"),
        ("~mods", b"a file, not a folder"),
    ]);
    let zip = stage_zip(&fixture);
    let inspection = fixture.inspect(&zip);
    assert_eq!(inspection.roots, vec![RootKind::Standard, RootKind::Legacy]);
    let before = fixture.state();
    assert!(fixture.start(&inspection).is_err());
    assert_eq!(fixture.state(), before);
    assert!(fixture.temp_folders("Mods").is_empty());
    assert!(journal_entries(&fixture.fx.paths.data_dir).is_empty());
}

#[test]
fn m1_paks_inside_and_outside_the_roots_are_refused() {
    let fixture = fixture(&[]);
    let zip = fixture.zip(
        "Half.zip",
        &[
            ("Mods/A/a.pak", b"a"),
            ("Loose/c.pak", b"c"),
            ("Extra/b.pak", b"b"),
        ],
    );
    let before = fixture.state();
    let inspection = fixture.inspect(&zip);
    assert!(inspection.blocked);
    let mixed = inspection
        .issues
        .iter()
        .find(|issue| issue.code == IssueCode::MixedRoots)
        .expect("mixed roots");
    assert_eq!(
        (mixed.severity, mixed.path.as_str()),
        (IssueSeverity::Block, "Extra/b.pak")
    );
    assert_eq!(inspection.roots, vec![RootKind::Standard]);
    let error = install_error(fixture.start(&inspection));
    assert!(matches!(
        error,
        InstallError::Blocked {
            reason: InstallBlock::Issues
        }
    ));
    assert_eq!(fixture.state(), before);
    assert_no_staging(&fixture);
}
