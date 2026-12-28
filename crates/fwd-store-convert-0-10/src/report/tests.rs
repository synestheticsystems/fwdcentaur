//! What the report does with files that others put into its folder while a run goes on.

use std::os::unix::fs::symlink;

use tempfile::TempDir;

use super::*;

/// A report that has begun, and a store that is none of its files.
fn report_and_store() -> (TempDir, Report, PathBuf) {
    let scratch = TempDir::new().unwrap();
    let store = scratch.path().join("store.sqlite");
    fs::write(&store, "a store").unwrap();
    let report = Report::begin(scratch.path().join("report")).unwrap();
    (scratch, report, store)
}

fn names_in(report: &Report) -> Vec<String> {
    let mut names: Vec<_> =
        fs::read_dir(&report.folder).unwrap().map(|entry| entry.unwrap().file_name().into_string().unwrap()).collect();
    names.sort();
    names
}

#[test]
fn a_link_under_a_name_of_the_report_does_not_lead_the_writing_into_the_store() {
    type Link = fn(&Path, &Path) -> std::io::Result<()>;
    for (sort, link) in [("hard", (|to, at| fs::hard_link(to, at)) as Link), ("symbolic", |to, at| symlink(to, at))] {
        let (_scratch, report, store) = report_and_store();
        link(&store, &report.path(OLD_BUILD)).unwrap();
        report.of_the_old_build("nothing left").unwrap();
        assert_eq!(fs::read_to_string(&store).unwrap(), "a store", "over a {sort} link");
        assert_eq!(fs::read_to_string(report.path(OLD_BUILD)).unwrap(), "nothing left");
        assert_eq!(names_in(&report), [OLD_BUILD]);
    }
}

#[test]
fn a_draft_that_somebody_else_put_there_is_not_written_into() {
    let (_scratch, report, store) = report_and_store();
    let draft = report.path("old-build.txt.draft");
    fs::hard_link(&store, &draft).unwrap();
    let written = report.of_the_old_build("nothing left");
    assert!(matches!(&written, Err(ReportError { path, .. }) if *path == draft), "{written:?}");
    assert_eq!(fs::read_to_string(&store).unwrap(), "a store");
    assert_eq!(names_in(&report), ["old-build.txt.draft"]);
}

/// A run writes some of its files again once it failed, and is then to say what went wrong and not that a draft is
/// there.
#[test]
fn a_text_that_cannot_get_its_name_leaves_no_draft_in_the_way_of_the_next() {
    let (_scratch, report, _) = report_and_store();
    fs::create_dir(report.path(OLD_BUILD)).unwrap();
    report.of_the_old_build("nothing left").unwrap_err();
    assert_eq!(names_in(&report), [OLD_BUILD]);
    fs::remove_dir(report.path(OLD_BUILD)).unwrap();
    report.of_the_old_build("nothing left").unwrap();
}
