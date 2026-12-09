//! Item files follow their mod (PLAN §15, approved 2026-12-09): off (alone, with Disable all or
//! through a group) brings them home into the mod folder, on sends them out again, Trash and
//! delete take them along, and nothing that moves them runs while the game does.
#![allow(clippy::expect_used, clippy::disallowed_methods)]

mod archive_support;
mod install_support;
mod mods_support;
mod profiles_support;
mod support;

use std::fs;
use std::sync::atomic::Ordering;

use install_support::{
    InstallFixture, KNIT_ITEMS, KNIT_KEY, add_loader, fixture_with_loader, fixture_without_trash,
    install_knit, item_dir, item_names, recorded_items,
};
use mods_support::DATA;
use mods_support::manage::mods_error;
use profiles_support::{custom, snapshots, switch};
use remmods_core::mods::{
    BulkDeleteRequest, BulkRowResult, DeleteRequest, ModState, ModsError, ToggleRequest,
    TrashRequest,
};
use remmods_core::profiles::{ApplyDirection, EntryState, ProfileMode};

const KNIT_PAKS: [&str; 3] = ["CombatKnit_P.pak", "CombatKnit_P.ucas", "CombatKnit_P.utoc"];

fn knit_folder(fixture: &InstallFixture) -> Vec<String> {
    support::names_in(&fixture.fx.paks.join("Mods").join("CombatKnit_finemod"))
}

/// The knit folder when off: its item files home, its paks inert.
fn knit_off() -> Vec<String> {
    let mut names: Vec<String> = KNIT_ITEMS.iter().map(|name| (*name).to_owned()).collect();
    names.extend(KNIT_PAKS.iter().map(|name| format!("{name}-x")));
    names
}

fn toggle(fixture: &InstallFixture, key: &str, enable: bool, anyway: bool) -> ToggleRequest {
    ToggleRequest {
        targets: vec![fixture.fx.target(key)],
        enable,
        apply_while_running: anyway,
    }
}

#[test]
fn switching_off_brings_item_files_home_and_on_sends_them_out() {
    let fixture = fixture_with_loader(&[]);
    install_knit(&fixture);

    fixture.fx.toggle(&[KNIT_KEY], false).expect("off");

    assert!(item_names(&fixture).is_empty());
    assert_eq!(knit_folder(&fixture), knit_off());

    fixture.fx.toggle(&[KNIT_KEY], true).expect("on");

    assert_eq!(item_names(&fixture), KNIT_ITEMS);
    assert_eq!(knit_folder(&fixture), KNIT_PAKS);
    assert_eq!(recorded_items(&fixture, KNIT_KEY), KNIT_ITEMS);
}

#[test]
fn a_logic_mod_takes_its_item_files_through_the_folder_rename() {
    let fixture = fixture_with_loader(&[]);
    let zip = fixture.zip(
        "AnnaCS.zip",
        &[
            ("LogicMods/AnnaCS_P/AnnaCS_P.pak", b"pak"),
            ("LogicMods/AnnaCS_P/AnnaCS_P.ucas", b"ucas"),
            ("tkmod/PRD_AnnaCS.tkmod", b"item"),
        ],
    );
    let inspection = fixture.inspect(&zip);
    fixture.start(&inspection).expect("install");

    fixture.fx.toggle(&["Logic:AnnaCS_P"], false).expect("off");

    assert!(item_names(&fixture).is_empty());
    assert_eq!(
        support::names_in(&fixture.fx.paks.join("LogicMods").join(".disabled_AnnaCS_P")),
        ["AnnaCS_P.pak-x", "AnnaCS_P.ucas-x", "PRD_AnnaCS.tkmod"]
    );

    fixture.fx.toggle(&["Logic:AnnaCS_P"], true).expect("on");

    assert_eq!(item_names(&fixture), ["PRD_AnnaCS.tkmod"]);
    assert_eq!(
        support::names_in(&fixture.fx.paks.join("LogicMods").join("AnnaCS_P")),
        ["AnnaCS_P.pak", "AnnaCS_P.ucas"]
    );
}

#[test]
fn disable_all_brings_item_files_home() {
    let fixture = fixture_with_loader(&[("Mods/Other/Other.pak", DATA)]);
    install_knit(&fixture);

    fixture
        .fx
        .core
        .mods_disable_all(false)
        .expect("disable all");

    assert!(item_names(&fixture).is_empty());
    assert_eq!(knit_folder(&fixture), knit_off());
}

#[test]
fn a_group_switched_off_and_on_moves_item_files() {
    let fixture = fixture_with_loader(&[]);
    install_knit(&fixture);
    let id = custom(
        &fixture.fx,
        "Knit",
        ProfileMode::Additive,
        &[(KNIT_KEY, EntryState::Enabled)],
    );

    switch(&fixture.fx, &id, ApplyDirection::Off).expect("group off");

    assert!(item_names(&fixture).is_empty());
    assert_eq!(knit_folder(&fixture), knit_off());

    switch(&fixture.fx, &id, ApplyDirection::On).expect("group on");

    assert_eq!(item_names(&fixture), KNIT_ITEMS);
    assert_eq!(knit_folder(&fixture), KNIT_PAKS);
}

#[test]
fn the_running_game_refuses_every_toggle_that_moves_item_files() {
    let fixture = fixture_with_loader(&[]);
    install_knit(&fixture);
    let id = custom(
        &fixture.fx,
        "Knit",
        ProfileMode::Additive,
        &[(KNIT_KEY, EntryState::Enabled)],
    );
    let snapshots_before = snapshots(&fixture.fx).len();
    let before = fixture.state();
    fixture.fx.running.store(true, Ordering::SeqCst);

    let toggled = fixture
        .fx
        .core
        .mods_toggle(&toggle(&fixture, KNIT_KEY, false, true));
    let all = fixture.fx.core.mods_disable_all(true);
    let group = switch(&fixture.fx, &id, ApplyDirection::Off);

    assert!(matches!(mods_error(toggled), ModsError::GameRunningItems));
    assert!(matches!(mods_error(all), ModsError::GameRunningItems));
    assert!(matches!(mods_error(group), ModsError::GameRunningItems));
    assert_eq!(
        snapshots(&fixture.fx).len(),
        snapshots_before,
        "no undo snapshot"
    );
    assert_eq!(fixture.state(), before);
}

#[test]
fn a_toggle_without_item_files_still_applies_anyway_while_the_game_runs() {
    let fixture = fixture_with_loader(&[("Mods/Other/Other.pak", DATA)]);
    install_knit(&fixture);
    fixture.fx.running.store(true, Ordering::SeqCst);

    fixture
        .fx
        .core
        .mods_toggle(&toggle(&fixture, "Standard:Other", false, true))
        .expect("off anyway");

    assert!(fixture.exists("Mods/Other/Other.pak-x"));
    assert_eq!(item_names(&fixture), KNIT_ITEMS);
}

#[test]
fn an_item_file_in_both_places_stays_put_and_the_toggle_still_runs() {
    let fixture = fixture_with_loader(&[]);
    install_knit(&fixture);
    let copy = fixture
        .fx
        .paks
        .join("Mods/CombatKnit_finemod")
        .join(KNIT_ITEMS[0]);
    fs::write(&copy, b"second copy").expect("copy");

    fixture.fx.toggle(&[KNIT_KEY], false).expect("off");

    assert_eq!(item_names(&fixture), [KNIT_ITEMS[0]]);
    assert_eq!(knit_folder(&fixture), knit_off());
}

#[test]
fn without_the_item_folder_a_toggle_never_fails() {
    let fixture = fixture_with_loader(&[]);
    install_knit(&fixture);
    let gone = item_dir(&fixture).with_file_name("tkmod-elsewhere");
    fs::rename(item_dir(&fixture), &gone).expect("move the item folder away");

    fixture.fx.toggle(&[KNIT_KEY], false).expect("off");
    fixture.fx.toggle(&[KNIT_KEY], true).expect("on");

    assert_eq!(knit_folder(&fixture), KNIT_PAKS);
    assert_eq!(support::names_in(&gone), KNIT_ITEMS);
}

#[test]
fn a_refused_trash_moves_no_item_file() {
    let fixture = add_loader(fixture_without_trash(&[]));
    install_knit(&fixture);
    let before = fixture.state();

    let result = fixture.fx.core.mods_trash(&TrashRequest {
        target: fixture.fx.target(KNIT_KEY),
        apply_while_running: false,
    });

    assert!(
        matches!(mods_error(result), ModsError::TrashUnavailable { .. }),
        "trash refused"
    );
    assert_eq!(fixture.state(), before);
    assert_eq!(item_names(&fixture), KNIT_ITEMS);
}

#[test]
fn deleting_a_mod_permanently_deletes_its_item_files_too() {
    let fixture = fixture_with_loader(&[("Mods/Other/Other.pak", DATA)]);
    install_knit(&fixture);
    let target = fixture.fx.target(KNIT_KEY);
    let prepared = fixture
        .fx
        .core
        .mods_delete_prepare(&target)
        .expect("prepare");

    fixture
        .fx
        .core
        .mods_delete_permanently(&DeleteRequest {
            target,
            token: prepared.token,
            apply_while_running: false,
        })
        .expect("delete");

    assert!(item_names(&fixture).is_empty());
    assert!(!fixture.exists("Mods/CombatKnit_finemod"));
    assert!(recorded_items(&fixture, KNIT_KEY).is_empty());
}

#[test]
fn a_bulk_delete_deletes_the_item_files_of_every_mod_too() {
    let fixture = fixture_with_loader(&[("Mods/Other/Other.pak", DATA)]);
    install_knit(&fixture);
    let targets = vec![
        fixture.fx.target(KNIT_KEY),
        fixture.fx.target("Standard:Other"),
    ];
    let prepared = fixture
        .fx
        .core
        .mods_delete_prepare_many(&targets)
        .expect("prepare");

    let outcome = fixture
        .fx
        .core
        .mods_delete_many(&BulkDeleteRequest {
            targets,
            token: prepared.token.expect("token"),
            apply_while_running: false,
        })
        .expect("delete many");

    assert!(
        outcome
            .rows
            .iter()
            .all(|row| matches!(row.result, BulkRowResult::Deleted { leftover: None })),
        "{:?}",
        outcome.rows
    );
    assert!(item_names(&fixture).is_empty());
    assert!(!fixture.exists("Mods/CombatKnit_finemod"));
}

#[test]
fn a_mod_that_ships_off_keeps_its_item_files_home_until_switched_on() {
    let fixture = fixture_with_loader(&[]);
    let zip = fixture.zip(
        "CombatKnit_finemod.zip",
        &[
            ("CombatKnit_P.pak-x", b"pak"),
            ("CombatKnit_P.ucas-x", b"ucas"),
            ("CombatKnit_P.utoc-x", b"utoc"),
            ("tkmod/(Finemod)CombatKnit.tkmod", b"knit"),
        ],
    );
    let inspection = fixture.inspect(&zip);
    assert_eq!(inspection.candidates[0].payload, 0);

    fixture.start(&inspection).expect("install");

    assert!(item_names(&fixture).is_empty());
    assert_eq!(
        knit_folder(&fixture),
        [
            KNIT_ITEMS[0],
            "CombatKnit_P.pak-x",
            "CombatKnit_P.ucas-x",
            "CombatKnit_P.utoc-x"
        ]
    );
    assert_eq!(fixture.fx.row(KNIT_KEY).state, ModState::Disabled);

    fixture.fx.toggle(&[KNIT_KEY], true).expect("on");

    assert_eq!(item_names(&fixture), [KNIT_ITEMS[0]]);
    assert_eq!(knit_folder(&fixture), KNIT_PAKS);
}

#[test]
fn the_running_game_refuses_trash_and_delete_of_a_mod_with_item_files() {
    let fixture = fixture_with_loader(&[]);
    install_knit(&fixture);
    let target = fixture.fx.target(KNIT_KEY);
    let prepared = fixture
        .fx
        .core
        .mods_delete_prepare(&target)
        .expect("prepare");
    let before = fixture.state();
    fixture.fx.running.store(true, Ordering::SeqCst);

    let trashed = fixture.fx.core.mods_trash(&TrashRequest {
        target: target.clone(),
        apply_while_running: true,
    });
    let deleted = fixture.fx.core.mods_delete_permanently(&DeleteRequest {
        target,
        token: prepared.token,
        apply_while_running: true,
    });

    assert!(matches!(mods_error(trashed), ModsError::GameRunningItems));
    assert!(matches!(mods_error(deleted), ModsError::GameRunningItems));
    assert_eq!(fixture.state(), before);
}

#[test]
fn renaming_a_mod_keeps_its_item_files_owned() {
    let fixture = fixture_with_loader(&[]);
    install_knit(&fixture);

    fixture
        .fx
        .core
        .mods_rename(&remmods_core::mods::RenameRequest {
            target: fixture.fx.target(KNIT_KEY),
            new_name: "CombatKnit".to_owned(),
            apply_while_running: false,
        })
        .expect("rename");

    assert_eq!(recorded_items(&fixture, "Standard:CombatKnit"), KNIT_ITEMS);
    fixture
        .fx
        .toggle(&["Standard:CombatKnit"], false)
        .expect("off");
    assert!(item_names(&fixture).is_empty());
}
