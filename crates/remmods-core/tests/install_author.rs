//! The author asked for when a mod is dropped (PLAN §15, 2026-12-09): written into each
//! installed mod's `modinfo.json` after the commit, next to the fields the archive shipped.
#![allow(clippy::expect_used, clippy::disallowed_methods)]

mod archive_support;
mod install_support;
mod mods_support;
mod support;

use install_support::{InstallFixture, default_request, fixture};
use remmods_core::CoreError;
use remmods_core::install::{AuthorOutcome, InstallOutcome};
use remmods_core::mods::{MODINFO_FIELD_MAX_CHARS, ModsError};

const PAKS: &[(&str, &[u8])] = &[
    ("CombatKnit_P.pak", b"pak"),
    ("CombatKnit_P.ucas", b"ucas"),
    ("CombatKnit_P.utoc", b"utoc"),
];

fn modinfo(author: &str) -> String {
    format!(
        "{{\n  \"Version\": \"1.0\",\n  \"Category\": \"Misc\",\n  \"Description\": \"\",\n  \"Author\": \"{author}\"\n}}"
    )
}

fn install_with_author(
    fixture: &InstallFixture,
    zip: &str,
    files: &[(&str, &[u8])],
    author: &str,
) -> Result<InstallOutcome, CoreError> {
    let inspection = fixture.inspect(&fixture.zip(zip, files));
    let mut request = default_request(&inspection);
    request.author = author.to_owned();
    fixture.start_with(&request)
}

fn row_author(outcome: &InstallOutcome, key: &str) -> String {
    outcome
        .refreshed
        .snapshot
        .content
        .rows
        .iter()
        .find(|row| row.key == key)
        .map(|row| row.info.author.clone())
        .expect("installed row")
}

#[test]
fn the_author_goes_into_modinfo_json() {
    let fixture = fixture(&[]);
    let outcome = install_with_author(&fixture, "Mods.zip", PAKS, "  Finemod ").expect("install");
    assert_eq!(
        String::from_utf8(fixture.read("Mods/Mods/modinfo.json")).expect("UTF-8"),
        modinfo("Finemod")
    );
    assert_eq!(outcome.installed[0].author, Some(AuthorOutcome::Saved));
    assert_eq!(row_author(&outcome, "Standard:Mods"), "Finemod");
    assert!(
        outcome.installed[0].mod_ref.is_some(),
        "the ref comes from the scan after the write"
    );
}

#[test]
fn a_blank_author_writes_nothing() {
    let fixture = fixture(&[]);
    let outcome = install_with_author(&fixture, "Mods.zip", PAKS, "  ").expect("install");
    assert!(!fixture.exists("Mods/Mods/modinfo.json"));
    assert_eq!(outcome.installed[0].author, None);
    assert_eq!(row_author(&outcome, "Standard:Mods"), "Unknown");
}

#[test]
fn the_fields_the_archive_shipped_stay() {
    let fixture = fixture(&[]);
    let shipped =
        br#"{"Version": "2.0", "Category": "Outfit", "Description": "Knit", "Author": "Someone"}"#;
    let files: &[(&str, &[u8])] = &[
        ("Cool/modinfo.json", shipped),
        ("Cool/x.pak", b"pak"),
        ("Cool/x.ucas", b"ucas"),
    ];
    install_with_author(&fixture, "Cool.zip", files, "Finemod").expect("install");
    assert_eq!(
        String::from_utf8(fixture.read("Mods/Cool/modinfo.json")).expect("UTF-8"),
        "{\n  \"Version\": \"2.0\",\n  \"Category\": \"Outfit\",\n  \"Description\": \"Knit\",\n  \"Author\": \"Finemod\"\n}"
    );
    assert!(
        support::names_in(&support::join_rel(&fixture.fx.paks, "Mods/Cool"))
            .iter()
            .all(|name| !name.contains(".backup.")),
        "a plain file needs no backup"
    );
}

#[test]
fn a_shipped_file_with_other_keys_is_backed_up_first() {
    let fixture = fixture(&[]);
    let shipped = br#"{"Author": "Someone", "Url": "https://example.invalid"}"#;
    let files: &[(&str, &[u8])] = &[
        ("Cool/modinfo.json", shipped),
        ("Cool/x.pak", b"pak"),
        ("Cool/x.ucas", b"ucas"),
    ];
    install_with_author(&fixture, "Cool.zip", files, "Finemod").expect("install");
    let names = support::names_in(&support::join_rel(&fixture.fx.paks, "Mods/Cool"));
    let backups: Vec<&String> = names
        .iter()
        .filter(|name| name.starts_with("modinfo.json.backup."))
        .collect();
    assert_eq!(backups.len(), 1, "{names:?}");
    assert_eq!(
        fixture.read(&format!("Mods/Cool/{}", backups[0])),
        shipped.to_vec()
    );
    assert_eq!(
        String::from_utf8(fixture.read("Mods/Cool/modinfo.json")).expect("UTF-8"),
        modinfo("Finemod")
    );
}

#[test]
fn every_part_of_a_several_folder_archive_gets_the_author() {
    let fixture = fixture(&[]);
    let base = "Stage/Polaris/Content/Paks";
    let files: Vec<(String, &[u8])> = vec![
        (format!("{base}/Mods/STG/Stage_P.pak"), b"stage"),
        (format!("{base}/~mods/Music_P.pak"), b"music"),
    ];
    let refs: Vec<(&str, &[u8])> = files.iter().map(|(n, d)| (n.as_str(), *d)).collect();
    let outcome = install_with_author(&fixture, "Stage.zip", &refs, "PRD").expect("install");
    assert_eq!(outcome.installed.len(), 2);
    for item in &outcome.installed {
        assert_eq!(item.author, Some(AuthorOutcome::Saved), "{}", item.key);
        assert_eq!(row_author(&outcome, &item.key), "PRD");
    }
    assert!(fixture.exists("Mods/STG/modinfo.json"));
}

#[test]
fn a_too_long_author_is_refused_before_anything_changes() {
    let fixture = fixture(&[]);
    let zip = fixture.zip("Mods.zip", PAKS);
    let inspection = fixture.inspect(&zip);
    let before = fixture.state();
    let mut request = default_request(&inspection);
    request.author = "a".repeat(MODINFO_FIELD_MAX_CHARS + 1);
    let result = fixture.start_with(&request);
    assert!(
        matches!(
            result,
            Err(CoreError::Mods(ModsError::FieldTooLong { field: "author" }))
        ),
        "{result:?}"
    );
    assert_eq!(fixture.state(), before);
}
