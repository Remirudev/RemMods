//! The loader's item files at install (PLAN §15, approved 2026-12-09): an archive's `.tkmod`
//! files go into `Content/Binary/Mods/tkmod`, owned by the mod in `mod-meta.json`.
#![allow(clippy::expect_used, clippy::disallowed_methods)]

mod archive_support;
mod install_support;
mod mods_support;
mod support;

use std::sync::atomic::Ordering;

use install_support::{
    InstallFixture, KNIT, KNIT_ITEMS, KNIT_KEY, default_request, fixture, has_issue, install_error,
    install_knit, item_dir, item_names, recorded_items,
};
use remmods_core::CoreError;
use remmods_core::install::{InstallBlock, InstallError, IssueCode, IssueSeverity, ItemFileState};
use remmods_core::mods::ModsError;

fn with_loader(entries: &[(&str, &[u8])]) -> InstallFixture {
    install_support::fixture_with_loader(entries)
}

fn items(fixture: &InstallFixture) -> Vec<String> {
    item_names(fixture)
}

fn item_bytes(fixture: &InstallFixture, name: &str) -> Vec<u8> {
    std::fs::read(item_dir(fixture).join(name)).expect("item file")
}

#[test]
fn item_files_are_listed_and_installed_into_the_loader_folder() {
    let fixture = with_loader(&[]);
    let inspection = fixture.inspect(&fixture.zip("CombatKnit_finemod.zip", KNIT));

    let candidate = &inspection.candidates[0];
    let listed: Vec<(&str, ItemFileState)> = candidate
        .item_files
        .iter()
        .map(|item| (item.name.as_str(), item.state))
        .collect();
    assert_eq!(
        listed,
        [
            (KNIT_ITEMS[0], ItemFileState::New),
            (KNIT_ITEMS[1], ItemFileState::New)
        ]
    );
    assert!(!inspection.blocked);
    assert!(!has_issue(
        &inspection,
        IssueSeverity::Info,
        IssueCode::NestedArchive
    ));

    let outcome = fixture.start(&inspection).expect("install");

    assert_eq!(outcome.installed[0].key, KNIT_KEY);
    assert_eq!(outcome.installed[0].items, 2);
    assert_eq!(items(&fixture), KNIT_ITEMS);
    assert_eq!(item_bytes(&fixture, KNIT_ITEMS[0]), b"knit");
    assert_eq!(
        support::names_in(&fixture.fx.paks.join("Mods").join("CombatKnit_finemod")),
        ["CombatKnit_P.pak", "CombatKnit_P.ucas", "CombatKnit_P.utoc"]
    );
    assert_eq!(recorded_items(&fixture, KNIT_KEY), KNIT_ITEMS);
}

#[test]
fn without_the_loader_folder_item_files_are_not_installed() {
    let fixture = fixture(&[]);
    let inspection = fixture.inspect(&fixture.zip("CombatKnit_finemod.zip", KNIT));

    assert!(
        inspection.candidates[0]
            .item_files
            .iter()
            .all(|item| item.state == ItemFileState::NoFolder)
    );
    assert!(has_issue(
        &inspection,
        IssueSeverity::Warn,
        IssueCode::ItemFolderMissing
    ));

    let outcome = fixture.start(&inspection).expect("install");

    assert_eq!(outcome.installed[0].items, 0);
    let content = fixture.fx.paks.parent().expect("Content folder");
    assert!(!content.join("Binary").exists(), "item folder created");
    assert_eq!(
        support::names_in(&fixture.fx.paks.join("Mods").join("CombatKnit_finemod")),
        ["CombatKnit_P.pak", "CombatKnit_P.ucas", "CombatKnit_P.utoc"]
    );
    assert!(recorded_items(&fixture, KNIT_KEY).is_empty());
}

#[test]
fn a_same_name_file_from_elsewhere_needs_replace_items() {
    let fixture = with_loader(&[]);
    support::write_tree(&item_dir(&fixture), &[(KNIT_ITEMS[0], b"by hand")]);
    let inspection = fixture.inspect(&fixture.zip("CombatKnit_finemod.zip", KNIT));
    let states: Vec<ItemFileState> = inspection.candidates[0]
        .item_files
        .iter()
        .map(|item| item.state)
        .collect();
    assert_eq!(states, [ItemFileState::Foreign, ItemFileState::New]);
    assert!(has_issue(
        &inspection,
        IssueSeverity::Warn,
        IssueCode::ItemFileForeign
    ));
    let before = fixture.state();
    let mut request = default_request(&inspection);
    request.picks[0].replace_items = false;

    let error = install_error(fixture.start_with(&request));

    assert!(
        matches!(
            error,
            InstallError::Blocked {
                reason: InstallBlock::ItemsNotConfirmed
            }
        ),
        "{error:?}"
    );
    assert_eq!(fixture.state(), before);
    assert_eq!(item_bytes(&fixture, KNIT_ITEMS[0]), b"by hand");
}

#[test]
fn an_item_file_another_mod_owns_blocks_the_install() {
    let fixture = with_loader(&[]);
    install_knit(&fixture);
    let other = fixture.zip(
        "Other.zip",
        &[
            ("Other_P.pak", b"other"),
            ("tkmod/(Finemod)CombatKnit.tkmod", b"other item"),
        ],
    );

    let inspection = fixture.inspect(&other);

    let item = &inspection.candidates[0].item_files[0];
    assert_eq!(item.state, ItemFileState::Owned);
    assert_eq!(item.owner.as_deref(), Some(KNIT_KEY));
    assert!(inspection.blocked);
    assert!(has_issue(
        &inspection,
        IssueSeverity::Block,
        IssueCode::ItemFileOwned
    ));
}

#[test]
fn reinstalling_swaps_the_owned_item_files() {
    let fixture = with_loader(&[]);
    install_knit(&fixture);
    let newer: Vec<(&str, &[u8])> = vec![
        ("CombatKnit_P.pak", b"pak 2"),
        ("CombatKnit_P.ucas", b"ucas 2"),
        ("CombatKnit_P.utoc", b"utoc 2"),
        ("tkmod/(Finemod)CombatKnit.tkmod", b"knit 2"),
    ];
    let inspection = fixture.inspect(&fixture.zip("CombatKnit_finemod.zip", &newer));
    let candidate = &inspection.candidates[0];
    assert!(candidate.existing.is_some());
    assert_eq!(candidate.item_files[0].state, ItemFileState::Replaces);

    let outcome = fixture.start(&inspection).expect("reinstall");

    assert_eq!(outcome.installed[0].items, 1);
    assert_eq!(items(&fixture), [KNIT_ITEMS[0]]);
    assert_eq!(item_bytes(&fixture, KNIT_ITEMS[0]), b"knit 2");
    assert_eq!(recorded_items(&fixture, KNIT_KEY), [KNIT_ITEMS[0]]);
}

#[test]
fn item_files_beside_the_root_folder_go_to_the_only_mod() {
    let fixture = with_loader(&[]);
    let zip = fixture.zip(
        "AnnaCS.zip",
        &[
            ("LogicMods/AnnaCS_P/AnnaCS_P.pak", b"pak"),
            ("LogicMods/AnnaCS_P/AnnaCS_P.ucas", b"ucas"),
            ("tkmod/PRD_AnnaCS.tkmod", b"item"),
        ],
    );

    let inspection = fixture.inspect(&zip);

    assert_eq!(inspection.candidates.len(), 1);
    assert_eq!(
        inspection.candidates[0].item_files[0].name,
        "PRD_AnnaCS.tkmod"
    );
    assert!(!has_issue(
        &inspection,
        IssueSeverity::Info,
        IssueCode::OutsideRoot
    ));
    fixture.start(&inspection).expect("install");
    assert_eq!(items(&fixture), ["PRD_AnnaCS.tkmod"]);
    assert_eq!(
        recorded_items(&fixture, "Logic:AnnaCS_P"),
        ["PRD_AnnaCS.tkmod"]
    );
}

#[test]
fn with_several_mods_stray_item_files_stay_out() {
    let fixture = with_loader(&[]);
    let zip = fixture.zip(
        "Pack.zip",
        &[
            ("A/A.pak", b"a"),
            ("B/B.pak", b"b"),
            ("Shared.tkmod", b"item"),
        ],
    );

    let inspection = fixture.inspect(&zip);

    assert_eq!(inspection.candidates.len(), 2);
    assert!(
        inspection
            .candidates
            .iter()
            .all(|candidate| candidate.item_files.is_empty())
    );
    assert!(has_issue(
        &inspection,
        IssueSeverity::Info,
        IssueCode::ItemFilesUnassigned
    ));
    assert!(!has_issue(
        &inspection,
        IssueSeverity::Info,
        IssueCode::ExtraFiles
    ));
    fixture.start(&inspection).expect("install");
    assert!(items(&fixture).is_empty());
}

#[test]
fn two_item_files_with_one_name_block() {
    let fixture = with_loader(&[]);
    let zip = fixture.zip(
        "Twice.zip",
        &[
            ("Twice_P.pak", b"pak"),
            ("tkmod/item.tkmod", b"one"),
            ("extra/ITEM.tkmod", b"two"),
        ],
    );

    let inspection = fixture.inspect(&zip);

    assert!(inspection.blocked);
    assert!(has_issue(
        &inspection,
        IssueSeverity::Block,
        IssueCode::ItemFileDuplicate
    ));
}

#[test]
fn the_running_game_refuses_an_install_with_item_files_even_when_applied_anyway() {
    let fixture = with_loader(&[]);
    let inspection = fixture.inspect(&fixture.zip("CombatKnit_finemod.zip", KNIT));
    let before = fixture.state();
    fixture.fx.running.store(true, Ordering::SeqCst);
    let mut request = default_request(&inspection);
    request.apply_while_running = true;

    let result = fixture.start_with(&request);

    assert!(
        matches!(result, Err(CoreError::Mods(ModsError::GameRunningItems))),
        "{result:?}"
    );
    assert_eq!(fixture.state(), before);
    assert!(items(&fixture).is_empty());
}

#[test]
fn a_mod_without_item_files_still_installs_while_the_game_runs_when_applied_anyway() {
    let fixture = with_loader(&[]);
    let plain: Vec<(&str, &[u8])> = KNIT[..3].to_vec();
    let inspection = fixture.inspect(&fixture.zip("CombatKnit_finemod.zip", &plain));
    fixture.fx.running.store(true, Ordering::SeqCst);
    let mut request = default_request(&inspection);
    request.apply_while_running = true;

    fixture.start_with(&request).expect("install");

    assert!(fixture.exists("Mods/CombatKnit_finemod/CombatKnit_P.pak"));
}
