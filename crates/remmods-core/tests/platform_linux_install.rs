//! Linux-only install cases (P4 spec §8.2 L-I1–L-I3): symlinks in staging and as sources,
//! case-variant roots, archive modes never reaching the disk.
#![cfg(target_os = "linux")]
#![allow(clippy::disallowed_methods, clippy::expect_used)]

mod archive_support;
mod install_support;
mod mods_support;
mod support;

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};

use archive_support::{CraftEntry, ZipCraft};
use install_support::{
    KNIT_KEY, default_request, fixture, fixture_with_loader, has_issue, install_knit, item_dir,
    recorded_items,
};
use remmods_core::install::{
    InspectOptions, IssueCode, IssueSeverity, ItemFileState, NameOverride, SourceReject,
    classify_source,
};
use remmods_core::mods::{BulkRowResult, BulkTrashRequest, ModsError, TrashRequest};
use remmods_core::safe_fs::{FaultPlan, FsError, Scope};

#[test]
fn l_i1_symlinks_are_refused() {
    let fixture = fixture(&[("Mods/Other/o.pak", b"o")]);
    let app_dirs = [fixture.fx.paths.data_dir.as_path()];
    let scope = Scope::for_paks(&fixture.fx.paks, &app_dirs).expect("scope");
    let guard = fixture.fx.core.ops.write(scope).expect("guard");
    let staging = guard
        .create_staging(&fixture.fx.paks.join("Mods"), mods_support::manage::HEX)
        .expect("staging");
    let elsewhere = fixture.src.join("elsewhere");
    fs::create_dir(&elsewhere).expect("dir");
    symlink(&elsewhere, staging.path().join("sub")).expect("plant link");
    let refused = staging.create_file(&["sub".to_owned(), "x.pak-x".to_owned()]);
    assert!(refused.is_err());
    assert!(
        support::names_in(&elsewhere).is_empty(),
        "nothing written through the link"
    );
    fs::remove_file(staging.path().join("sub")).expect("remove link");
    guard.discard_staging(staging).expect("discard");

    symlink(&elsewhere, fixture.src.join("link")).expect("source link");
    assert_eq!(
        classify_source(&fixture.src.join("link"), Some(&fixture.fx.paks)),
        Err(SourceReject::Link)
    );
}

#[test]
fn l_i2_case_variant_roots_make_the_target_ambiguous() {
    let fixture = fixture(&[("Mods/Cool/a.pak", b"a"), ("mods/Cool/b.pak", b"b")]);
    let zip = fixture.zip("Cool.zip", &[("Cool/x.pak", b"p")]);
    let inspection = fixture.inspect(&zip);
    assert!(
        has_issue(&inspection, IssueSeverity::Block, IssueCode::Ambiguous),
        "{inspection:?}"
    );
    assert!(fixture.start(&inspection).is_err());
}

#[test]
fn l_i3_archive_modes_are_ignored() {
    let fixture = fixture(&[]);
    let zip = ZipCraft::new()
        .with(CraftEntry {
            unix_mode: Some(0o104_755),
            ..CraftEntry::file("Cool/x.pak", b"setuid?")
        })
        .write(&fixture.src, "Mode.zip");
    let inspection = fixture.inspect(&zip);
    fixture.start(&inspection).expect("install");
    let path = fixture.fx.paks.join("Mods").join("Cool").join("x.pak");
    let mode = fs::metadata(path).expect("metadata").permissions().mode();
    assert_eq!(mode & 0o7111, 0, "mode {mode:o}");
}

const KNIT_ITEMS: [&str; 4] = [
    "(Finemod)CombatKnit.tkmod",
    "(Finemod)CombatKnitACC1.tkmod",
    "(Finemod)CombatKnitACC2.tkmod",
    "(Finemod)CombatKnitLonghair2.tkmod",
];

/// The owner's case of 2026-12-09 (PLAN §15): CombatKnit installed without its item files, the
/// four copied into the item folder by hand, then the archive dropped again under the same name
/// with Replace and Replace item files on.
#[test]
fn l_i4_hand_copied_item_files_go_to_the_trash_when_replaced() {
    let fixture = fixture(&[
        ("Mods/CombatKnit_finemod/CombatKnit_P.pak", b"pak"),
        ("Mods/CombatKnit_finemod/CombatKnit_P.ucas", b"ucas"),
        ("Mods/CombatKnit_finemod/CombatKnit_P.utoc", b"utoc"),
    ]);
    let item_dir = fixture
        .fx
        .paks
        .parent()
        .expect("Content folder")
        .join("Binary/Mods/tkmod");
    fs::create_dir_all(&item_dir).expect("item folder");
    for name in KNIT_ITEMS.iter().chain(["PRD_AnnaCS.tkmod"].iter()) {
        fs::write(item_dir.join(name), b"by hand").expect("hand copy");
    }
    let mut files: Vec<(String, &[u8])> = vec![
        ("CombatKnit_P.pak".to_owned(), b"pak"),
        ("CombatKnit_P.ucas".to_owned(), b"ucas"),
        ("CombatKnit_P.utoc".to_owned(), b"utoc"),
    ];
    files.extend(
        KNIT_ITEMS
            .iter()
            .map(|name| (format!("tkmod/{name}"), &b"from zip"[..])),
    );
    let files: Vec<(&str, &[u8])> = files
        .iter()
        .map(|(name, data)| (name.as_str(), *data))
        .collect();
    let zip = fixture.zip("Mods.zip", &files);
    let options = InspectOptions {
        names: vec![NameOverride {
            id: 0,
            name: "CombatKnit_finemod".to_owned(),
        }],
        ..InspectOptions::default()
    };

    let inspection = fixture.inspect_with(&zip, &options);

    let candidate = &inspection.candidates[0];
    assert!(candidate.existing.is_some());
    assert!(
        candidate
            .item_files
            .iter()
            .all(|item| item.state == ItemFileState::Foreign)
    );

    fixture.start(&inspection).expect("install");

    let mut expected: Vec<&str> = KNIT_ITEMS.to_vec();
    expected.push("PRD_AnnaCS.tkmod");
    expected.sort_unstable();
    assert_eq!(support::names_in(&item_dir), expected);
    for name in KNIT_ITEMS {
        assert_eq!(fs::read(item_dir.join(name)).expect("item"), b"from zip");
    }
    assert_eq!(
        fs::read(item_dir.join("PRD_AnnaCS.tkmod")).expect("item"),
        b"by hand"
    );
    assert_eq!(
        support::names_in(&fixture.fx.paks.join("Mods/CombatKnit_finemod")),
        ["CombatKnit_P.pak", "CombatKnit_P.ucas", "CombatKnit_P.utoc"]
    );
    let trashed = support::names_in(&mods_support::manage::trash_dir(&fixture.fx).join("files"));
    for name in KNIT_ITEMS {
        assert!(
            trashed.contains(&name.to_owned()),
            "{name} not in {trashed:?}"
        );
    }
    assert!(
        trashed
            .iter()
            .any(|name| name.starts_with("_CombatKnit_finemod_tmp_")),
        "{trashed:?}"
    );
    let recorded = &fixture.meta()["mods"]["Standard:CombatKnit_finemod"]["tkmods"];
    assert_eq!(recorded.as_array().map(Vec::len), Some(4));

    fixture
        .fx
        .toggle(&["Standard:CombatKnit_finemod"], false)
        .expect("off");
    assert_eq!(support::names_in(&item_dir), ["PRD_AnnaCS.tkmod"]);
    fixture
        .fx
        .toggle(&["Standard:CombatKnit_finemod"], true)
        .expect("on");
    assert_eq!(support::names_in(&item_dir), expected);
}

#[test]
fn l_i5_the_trash_takes_a_mods_item_files_along() {
    let fixture = install_support::fixture_with_loader(&[]);
    install_support::install_knit(&fixture);
    let item_dir = install_support::item_dir(&fixture);

    fixture
        .fx
        .core
        .mods_trash(&remmods_core::mods::TrashRequest {
            target: fixture.fx.target(install_support::KNIT_KEY),
            apply_while_running: false,
        })
        .expect("trash");

    assert!(support::names_in(&item_dir).is_empty());
    let trashed = mods_support::manage::trash_dir(&fixture.fx)
        .join("files")
        .join("CombatKnit_finemod");
    let mut expected: Vec<&str> = install_support::KNIT_ITEMS.to_vec();
    expected.extend(["CombatKnit_P.pak", "CombatKnit_P.ucas", "CombatKnit_P.utoc"]);
    assert_eq!(support::names_in(&trashed), expected);
}

#[test]
fn l_i6_a_failed_trash_sends_the_item_files_back_out() {
    let fixture = fixture_with_loader(&[]);
    install_knit(&fixture);
    let items = item_dir(&fixture);
    fixture.fx.core.inject_batch_fault(FaultPlan {
        fail_before: Some(0),
        ..FaultPlan::default()
    });

    let result = fixture.fx.core.mods_trash(&TrashRequest {
        target: fixture.fx.target(KNIT_KEY),
        apply_while_running: false,
    });

    let error = mods_support::manage::mods_error(result);
    assert!(
        matches!(error, ModsError::Fs(FsError::Io { op: "trash", .. })),
        "the trash failed after the item files came home: {error:?}"
    );
    assert_eq!(support::names_in(&items), install_support::KNIT_ITEMS);
    assert_eq!(
        support::names_in(&fixture.fx.paks.join("Mods/CombatKnit_finemod")),
        ["CombatKnit_P.pak", "CombatKnit_P.ucas", "CombatKnit_P.utoc"]
    );
    fixture
        .fx
        .toggle(&[KNIT_KEY], false)
        .expect("still switches off");
    assert!(support::names_in(&items).is_empty());
}

#[test]
fn l_i7_the_bulk_trash_takes_item_files_along() {
    let fixture = fixture_with_loader(&[("Mods/Other/Other.pak", b"other")]);
    install_knit(&fixture);

    let outcome = fixture
        .fx
        .core
        .mods_trash_many(&BulkTrashRequest {
            targets: vec![
                fixture.fx.target(KNIT_KEY),
                fixture.fx.target("Standard:Other"),
            ],
            apply_while_running: false,
        })
        .expect("trash many");

    assert!(
        outcome
            .rows
            .iter()
            .all(|row| matches!(row.result, BulkRowResult::Trashed { .. })),
        "{:?}",
        outcome.rows
    );
    assert!(support::names_in(&item_dir(&fixture)).is_empty());
    let trashed = mods_support::manage::trash_dir(&fixture.fx)
        .join("files")
        .join("CombatKnit_finemod");
    for name in install_support::KNIT_ITEMS {
        assert!(trashed.join(name).is_file(), "{name} trashed with its mod");
    }
}

/// The same-name files go to the Trash before the install's rename batch (PLAN §15): when that
/// batch fails they stay there, and the next try installs the mod's own copies as new.
#[test]
fn l_i8_a_failed_install_leaves_replaced_item_files_in_the_trash() {
    let fixture = fixture_with_loader(&[]);
    let items = item_dir(&fixture);
    let foreign = install_support::KNIT_ITEMS[0];
    fs::write(items.join(foreign), b"by hand").expect("hand copy");
    let zip = fixture.zip("CombatKnit_finemod.zip", install_support::KNIT);
    let inspection = fixture.inspect(&zip);
    assert_eq!(
        inspection.candidates[0].item_files[0].state,
        ItemFileState::Foreign
    );
    fixture.fx.core.inject_batch_fault(FaultPlan {
        fail_before: Some(0),
        ..FaultPlan::default()
    });

    assert!(fixture.start_with(&default_request(&inspection)).is_err());

    assert!(support::names_in(&items).is_empty());
    assert!(!fixture.exists("Mods/CombatKnit_finemod"));
    let trashed = support::names_in(&mods_support::manage::trash_dir(&fixture.fx).join("files"));
    assert_eq!(trashed, [foreign]);

    let again = fixture.inspect(&zip);
    assert!(
        again.candidates[0]
            .item_files
            .iter()
            .all(|item| item.state == ItemFileState::New)
    );
    fixture.start(&again).expect("install");
    assert_eq!(support::names_in(&items), install_support::KNIT_ITEMS);
    assert_eq!(
        recorded_items(&fixture, KNIT_KEY),
        install_support::KNIT_ITEMS
    );
}
