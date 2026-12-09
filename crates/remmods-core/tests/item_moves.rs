#![allow(clippy::expect_used)]

//! Item moves (PLAN §15): a `.tkmod` file between a mod folder and the loader's item folder, in
//! the same journaled, never-replacing batches as every other rename.

mod support;

use std::path::{Path, PathBuf};

use chrono::Local;
use remmods_core::safe_fs::{FsError, RenameOp, Scope};

use support::{FsFixture, crash_after, fail_before, names_in, options};

fn item_dir(fixture: &FsFixture) -> PathBuf {
    support::join_rel(&fixture.root, "Binary/Mods/tkmod")
}

/// `Mods/Knit` with a pak and its item file at home, an empty item folder, and a Logic mod.
fn knit_mod() -> FsFixture {
    let fixture = support::fs_fixture();
    support::write_tree(
        &fixture.paks,
        &[
            ("Mods/Knit/Knit.pak", b"pak"),
            ("Mods/Knit/Knit.tkmod", b"item"),
            ("LogicMods/X/X.pak", b"xpak"),
        ],
    );
    support::write_tree(&fixture.root, &[("Binary/Mods/tkmod/", b"")]);
    fixture
}

fn out_op(fixture: &FsFixture, folder: &str, name: &str) -> RenameOp {
    RenameOp {
        from: fixture.path(folder).join(name),
        to: item_dir(fixture).join(name),
        is_dir: false,
    }
}

fn home_op(fixture: &FsFixture, folder: &str, name: &str) -> RenameOp {
    RenameOp {
        from: item_dir(fixture).join(name),
        to: fixture.path(folder).join(name),
        is_dir: false,
    }
}

fn item_op(from: &Path, to: &Path) -> RenameOp {
    RenameOp {
        from: from.to_path_buf(),
        to: to.to_path_buf(),
        is_dir: false,
    }
}

/// Paks and the item folder (when there is one) as one comparable listing.
fn state(fixture: &FsFixture) -> (Vec<String>, Vec<String>) {
    let item = item_dir(fixture);
    let items = if item.is_dir() {
        support::tree_listing(&item)
    } else {
        Vec::new()
    };
    (support::tree_listing(&fixture.paks), items)
}

/// Runs `ops` expecting a refusal before anything moved, with no journal entry left.
fn assert_refused(fixture: &FsFixture, ops: &[RenameOp]) -> FsError {
    let before = state(fixture);
    let gate = fixture.gate();
    let guard = gate.write(fixture.scope()).expect("write guard");

    let error = guard
        .rename_batch(ops, &options(None))
        .expect_err("refused");

    assert_eq!(state(fixture), before);
    assert_eq!(support::journal_entries(&fixture.journal_path()), 0);
    error
}

#[test]
fn the_scope_finds_the_item_folder_beside_paks_in_any_case() {
    let fixture = support::fs_fixture();
    support::write_tree(&fixture.root, &[("Binary/MODS/TkMod/", b"")]);

    let scope = fixture.scope();

    let expected = support::join_rel(&fixture.root, "Binary/MODS/TkMod");
    assert_eq!(scope.item_dir(), Some(expected.as_path()));
    assert_eq!(Scope::item_dir_for(&fixture.paks), Some(expected.clone()));
    assert!(scope.is_item_path(&expected.join("A.tkmod")));
    assert!(scope.is_item_path(&expected.join("b.TKMOD")));
    assert!(!scope.is_item_path(&expected.join("A.pak")));
    assert!(!scope.is_item_path(&expected.join(".tkmod")));
    assert!(!scope.is_item_path(&expected.join("sub").join("A.tkmod")));
}

#[test]
fn without_the_item_folder_the_scope_has_none() {
    let fixture = support::fs_fixture();
    support::write_tree(&fixture.root, &[("Binary/Mods/", b"")]);

    assert_eq!(fixture.scope().item_dir(), None);
    assert_eq!(Scope::item_dir_for(&fixture.paks), None);
}

#[test]
fn an_item_file_moves_out_and_back_home() {
    let fixture = knit_mod();
    let gate = fixture.gate();
    let guard = gate.write(fixture.scope()).expect("write guard");

    guard
        .rename_batch(
            &[out_op(&fixture, "Mods/Knit", "Knit.tkmod")],
            &options(None),
        )
        .expect("out");

    assert_eq!(names_in(&item_dir(&fixture)), ["Knit.tkmod"]);
    assert_eq!(names_in(&fixture.path("Mods/Knit")), ["Knit.pak"]);

    guard
        .rename_batch(
            &[home_op(&fixture, "Mods/Knit", "Knit.tkmod")],
            &options(None),
        )
        .expect("home");

    assert!(names_in(&item_dir(&fixture)).is_empty());
    assert_eq!(
        names_in(&fixture.path("Mods/Knit")),
        ["Knit.pak", "Knit.tkmod"]
    );
    assert_eq!(support::journal_entries(&fixture.journal_path()), 0);
}

#[test]
fn a_failed_batch_moves_the_item_file_back() {
    let fixture = knit_mod();
    let before = state(&fixture);
    let gate = fixture.gate();
    let guard = gate.write(fixture.scope()).expect("write guard");
    let ops = [
        fixture.op("Mods/Knit/Knit.pak", "Mods/Knit/Knit.pak-x", false),
        out_op(&fixture, "Mods/Knit", "Knit.tkmod"),
        fixture.op("LogicMods/X/X.pak", "LogicMods/X/X.pak-x", false),
    ];

    let result = guard.rename_batch(&ops, &options(fail_before(2)));

    assert!(matches!(result, Err(FsError::Batch(_))), "{result:?}");
    assert_eq!(state(&fixture), before);
    assert_eq!(support::journal_entries(&fixture.journal_path()), 0);
}

#[test]
fn a_crashed_item_move_is_rolled_back_by_the_next_session() {
    let fixture = knit_mod();
    let before = state(&fixture);
    {
        let gate = fixture.gate();
        let guard = gate.write(fixture.scope()).expect("write guard");
        let ops = [
            fixture.op("Mods/Knit/Knit.pak", "Mods/Knit/Knit.pak-x", false),
            out_op(&fixture, "Mods/Knit", "Knit.tkmod"),
        ];
        let result = guard.rename_batch(&ops, &options(crash_after(2)));
        assert!(matches!(result, Err(FsError::Batch(_))), "{result:?}");
    }
    assert_eq!(names_in(&item_dir(&fixture)), ["Knit.tkmod"]);

    let gate = fixture.gate();
    let guard = gate.write(fixture.scope()).expect("write guard");

    assert_eq!(guard.recovery().rolled_back, 2);
    assert_eq!(state(&fixture), before);
    assert_eq!(support::journal_entries(&fixture.journal_path()), 0);
}

#[test]
fn item_moves_follow_a_logic_folder_rename() {
    let fixture = knit_mod();
    support::write_tree(&item_dir(&fixture), &[("X.tkmod", b"x item")]);
    let gate = fixture.gate();
    let guard = gate.write(fixture.scope()).expect("write guard");
    let item = item_dir(&fixture).join("X.tkmod");
    let off = [
        fixture.op("LogicMods/X", "LogicMods/.disabled_X", true),
        fixture.op(
            "LogicMods/.disabled_X/X.pak",
            "LogicMods/.disabled_X/X.pak-x",
            false,
        ),
        item_op(&item, &fixture.path("LogicMods/.disabled_X/X.tkmod")),
    ];

    guard.rename_batch(&off, &options(None)).expect("off");

    assert_eq!(
        names_in(&fixture.path("LogicMods/.disabled_X")),
        ["X.pak-x", "X.tkmod"]
    );
    assert!(names_in(&item_dir(&fixture)).is_empty());

    let on = [
        fixture.op("LogicMods/.disabled_X", "LogicMods/X", true),
        fixture.op("LogicMods/X/X.pak-x", "LogicMods/X/X.pak", false),
        item_op(&fixture.path("LogicMods/X/X.tkmod"), &item),
    ];

    guard.rename_batch(&on, &options(None)).expect("on");

    assert_eq!(names_in(&fixture.path("LogicMods/X")), ["X.pak"]);
    assert_eq!(names_in(&item_dir(&fixture)), ["X.tkmod"]);
}

/// The install-replace shape: the old mod set aside, its item file brought home into it, the
/// new folder in place and its item file sent out under the vacated name.
fn replace_ops(fixture: &FsFixture) -> Vec<RenameOp> {
    let aside = "Mods/_Knit_tmp_0123456789abcdef0123456789abcdef";
    let item = item_dir(fixture).join("Knit.tkmod");
    vec![
        fixture.op("Mods/Knit", aside, true),
        item_op(&item, &fixture.path(aside).join("Knit.tkmod")),
        fixture.op("Mods/New", "Mods/Knit", true),
        item_op(&fixture.path("Mods/Knit/Knit.tkmod"), &item),
    ]
}

fn replace_fixture() -> FsFixture {
    let fixture = support::fs_fixture();
    support::write_tree(
        &fixture.paks,
        &[
            ("Mods/Knit/Knit.pak", b"old pak"),
            ("Mods/New/Knit.pak", b"new pak"),
            ("Mods/New/Knit.tkmod", b"new item"),
        ],
    );
    support::write_tree(
        &fixture.root,
        &[("Binary/Mods/tkmod/Knit.tkmod", b"old item")],
    );
    fixture
}

#[test]
fn a_replacing_batch_swaps_an_owned_item_file() {
    let fixture = replace_fixture();
    let gate = fixture.gate();
    let guard = gate.write(fixture.scope()).expect("write guard");

    guard
        .rename_batch_replacing(&replace_ops(&fixture), &options(None))
        .expect("replace");

    let aside = fixture.path("Mods/_Knit_tmp_0123456789abcdef0123456789abcdef");
    assert_eq!(names_in(&aside), ["Knit.pak", "Knit.tkmod"]);
    assert_eq!(
        std::fs::read(aside.join("Knit.tkmod")).expect("old item"),
        b"old item"
    );
    assert_eq!(names_in(&fixture.path("Mods/Knit")), ["Knit.pak"]);
    assert_eq!(
        std::fs::read(item_dir(&fixture).join("Knit.tkmod")).expect("new item"),
        b"new item"
    );
}

#[test]
fn a_failed_replacing_batch_restores_both_item_files() {
    let fixture = replace_fixture();
    let before = state(&fixture);
    let gate = fixture.gate();
    let guard = gate.write(fixture.scope()).expect("write guard");

    let result = guard.rename_batch_replacing(&replace_ops(&fixture), &options(fail_before(3)));

    assert!(matches!(result, Err(FsError::Batch(_))), "{result:?}");
    assert_eq!(state(&fixture), before);
}

#[test]
fn renames_that_bend_the_item_rules_are_refused() {
    let fixture = knit_mod();
    support::write_tree(&item_dir(&fixture), &[("Old.tkmod", b"old")]);
    let item = item_dir(&fixture);
    let knit = fixture.path("Mods/Knit");
    let cases = [
        // inside the item folder
        item_op(&item.join("Old.tkmod"), &item.join("New.tkmod")),
        // under another name
        item_op(&knit.join("Knit.tkmod"), &item.join("Other.tkmod")),
        // not an item file
        item_op(&knit.join("Knit.pak"), &item.join("Knit.pak")),
        // below the item folder
        item_op(
            &knit.join("Knit.tkmod"),
            &item.join("sub").join("Knit.tkmod"),
        ),
        // between two mod folders
        item_op(
            &knit.join("Knit.tkmod"),
            &fixture.path("LogicMods/X/Knit.tkmod"),
        ),
        // a folder
        RenameOp {
            from: knit.clone(),
            to: item.join("Knit.tkmod"),
            is_dir: true,
        },
    ];
    for op in cases {
        let error = assert_refused(&fixture, &[op]);
        assert!(
            matches!(
                error,
                FsError::InvalidBatch {
                    reason: "cross_folder"
                }
            ),
            "{error:?}"
        );
    }
}

#[test]
fn an_item_file_never_lands_beside_a_fold_equal_name() {
    let fixture = knit_mod();
    support::write_tree(&item_dir(&fixture), &[("KNIT.tkmod", b"foreign")]);

    let error = assert_refused(&fixture, &[out_op(&fixture, "Mods/Knit", "Knit.tkmod")]);

    assert!(matches!(error, FsError::TargetExists { .. }), "{error:?}");
}

#[test]
fn without_the_item_folder_no_item_move_runs() {
    let fixture = support::fs_fixture();
    support::write_tree(&fixture.paks, &[("Mods/Knit/Knit.tkmod", b"item")]);
    support::write_tree(&fixture.root, &[("Binary/Mods/", b"")]);

    let error = assert_refused(&fixture, &[out_op(&fixture, "Mods/Knit", "Knit.tkmod")]);

    assert!(
        matches!(
            error,
            FsError::InvalidBatch {
                reason: "cross_folder"
            }
        ),
        "{error:?}"
    );
}

#[test]
fn the_item_trash_takes_only_item_files_and_the_mod_trash_none() {
    let fixture = knit_mod();
    support::write_tree(&item_dir(&fixture), &[("Old.tkmod", b"old")]);
    let gate = fixture.gate();
    let guard = gate.write(fixture.scope()).expect("write guard");
    let env = support::trash_env(&fixture.root);
    let before = state(&fixture);

    let mod_file = guard
        .trash_item_files(&env, &[fixture.path("Mods/Knit/Knit.tkmod")], Local::now())
        .expect_err("a mod file is no item file");
    let item_file = guard
        .trash(&env, &[item_dir(&fixture).join("Old.tkmod")], Local::now())
        .expect_err("the mod trash takes no item file");

    assert!(
        matches!(mod_file, FsError::OutOfScope { .. }),
        "{mod_file:?}"
    );
    assert!(
        matches!(item_file, FsError::OutOfScope { .. }),
        "{item_file:?}"
    );
    assert_eq!(state(&fixture), before);
}
