//! The names in a data folder, the line of the signpost and the way here, held to fwd's own code.

use fwd_core::project::Paths;
use fwd_core::store_signpost::{FolderState, StoreSignpost, MOVE_THEM};

use super::*;

/// The paths by which fwd finds what is in the data folder `data`.
fn of_fwd(data: &Path) -> Paths {
    Paths { runtime_dir: data.join("runtime"), data_dir: data.to_owned() }
}

#[test]
fn the_stores_have_the_names_and_the_signpost_the_line_that_fwd_gives_them() {
    let scratch = TempDir::new().unwrap();
    let paths = of_fwd(scratch.path());
    assert_eq!(paths.store_path(), scratch.path().join(NEW_STORE));
    assert_eq!(paths.former_store_path(), scratch.path().join(OLD_STORE));
    StoreSignpost::write(&paths).unwrap();
    let written = fs::read_to_string(paths.former_store_path()).unwrap();
    let line = |text: &str| text.split_inclusive('\n').next().map(ToOwned::to_owned);
    assert_eq!(line(STORE_SIGNPOST), line(&written));
}

/// Whoever starts fwd on a folder that is still to be converted has nothing but its refusal to go by.
#[test]
fn fwd_refuses_a_folder_that_is_to_be_converted_by_naming_this_tool_and_its_place() {
    let (_scratch, data) = fixture::copy("migrated");
    let refusal = FolderState::read(&of_fwd(&data)).unwrap().refusal().expect("a folder that fwd refuses");
    let place = concat!("crates/", env!("CARGO_PKG_NAME"));
    assert!(Path::new(env!("CARGO_MANIFEST_DIR")).ends_with(place));
    let way = format!(
        "convert it with {}: fwd's source holds that tool, with its README, at {place}",
        env!("CARGO_PKG_NAME")
    );
    assert!(refusal.to_string().ends_with(&way), "{refusal}");
    // A folder whose projects have a store each becomes one to convert.
    assert!(MOVE_THEM.ends_with(concat!(", and ", env!("CARGO_PKG_NAME"), " converts it after")), "{MOVE_THEM}");
}
