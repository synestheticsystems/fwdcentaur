//! Copies a data folder for a test to change. The tests of the program take this file by its path, since a crate
//! that has only a program gives them nothing of its own.

use std::path::Path;

/// Makes `to` with all that `from` has, each thing with the permissions that it has there, since the judge compares
/// them.
pub fn copy_folder(from: &Path, to: &Path) {
    std::fs::create_dir(to).unwrap();
    std::fs::set_permissions(to, std::fs::metadata(from).unwrap().permissions()).unwrap();
    for entry in std::fs::read_dir(from).unwrap().map(Result::unwrap) {
        let to = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_folder(&entry.path(), &to);
        } else {
            std::fs::copy(entry.path(), to).unwrap();
        }
    }
}
