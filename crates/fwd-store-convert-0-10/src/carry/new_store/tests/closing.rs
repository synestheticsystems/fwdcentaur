//! What is asked of a store before it is done with: that SQLite finds it sound, and that it is one file.

use super::*;

#[test]
fn a_store_that_something_still_has_open_is_not_done_with() {
    let small = Small::new();
    small.write().unwrap();
    let open = Connection::open(small.path()).unwrap();
    open.execute_batch(r#"SELECT count(*) FROM "_ankurah_entity""#).unwrap();
    let left = close(&small.path());
    assert!(
        matches!(&left, Err(NewStoreError::NotOneFile(beside)) if beside.starts_with(small.scratch.path())),
        "{left:?}"
    );
    drop(open);
    close(&small.path()).unwrap();
}

/// The name with `-journal` is longer than a file system takes, so nobody can say whether such a file is there.
#[test]
fn a_store_beside_which_a_name_cannot_be_looked_up_is_not_done_with() {
    let small = Small::new();
    small.write().unwrap();
    let path = small.scratch.path().join("s".repeat(250));
    std::fs::rename(small.path(), &path).unwrap();
    let left = close(&path);
    let of_the_journal = |path: &Path| path.to_str().unwrap().ends_with("s-journal");
    assert!(matches!(&left, Err(NewStoreError::File(file)) if of_the_journal(&file.path)), "{left:?}");
}

#[test]
fn a_store_that_sqlite_finds_damaged_is_refused_with_what_it_finds() {
    let small = Small::new();
    small.write().unwrap();
    let store = Connection::open(small.path()).unwrap();
    let not_as_declared = r#"CREATE TABLE "a" ("b"); INSERT INTO "a" VALUES (NULL); PRAGMA writable_schema = ON;
        UPDATE "sqlite_schema" SET "sql" = 'CREATE TABLE "a" ("b" NOT NULL)' WHERE "name" = 'a';"#;
    store.execute_batch(not_as_declared).unwrap();
    drop(store);
    let damaged = close(&small.path());
    assert!(matches!(&damaged, Err(NewStoreError::Damaged(found)) if found == &["NULL value in a.b"]), "{damaged:?}");
}
