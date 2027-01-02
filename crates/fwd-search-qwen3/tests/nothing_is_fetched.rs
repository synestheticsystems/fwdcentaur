//! Loading the model fetches nothing, whatever is wrong with its files, though the library that runs it
//! has a download client compiled in.
//!
//! No made-up file passes for the first of the three, so what a wrong second or third file does is seen in
//! two other places: where each is read by itself (`src/model_files.rs`), and beside the model's own files
//! (`with_the_model_files.rs`), which also sees that the right files and a text embedded fetch nothing.
#![cfg(feature = "model")]

mod fetching;

use fetching::{connections_during, without_a_fetch};
use fwd_search_qwen3::{LoadError, Qwen3Embedder};
use std::net::TcpStream;
use std::path::Path;
use std::{env, fs};

const FILES: [&str; 3] = ["config.json", "tokenizer.json", "model.safetensors"];

/// Why nothing was loaded from `folder`, which has no files that pass for the model's.
fn refused(folder: &Path) -> LoadError {
    without_a_fetch(|| Qwen3Embedder::load(folder).err()).expect("no made-up file passes for the model's")
}

#[test]
fn a_fetch_would_be_counted() {
    let (_, connections) = connections_during(|| {
        let endpoint = env::var("HF_ENDPOINT").unwrap();
        TcpStream::connect(endpoint.strip_prefix("http://").unwrap()).unwrap();
    });
    assert_eq!(connections, 1);
}

#[test]
fn missing_files_are_not_fetched() {
    let folder = tempfile::tempdir().unwrap();
    let error = refused(folder.path());
    assert!(matches!(&error, LoadError::Missing { files, .. } if *files == FILES), "{error}");
}

#[test]
fn one_missing_file_of_the_three_is_not_fetched() {
    for missing in FILES {
        let folder = tempfile::tempdir().unwrap();
        for name in FILES.into_iter().filter(|name| *name != missing) {
            fs::write(folder.path().join(name), "not the model's").unwrap();
        }
        let error = refused(folder.path());
        assert!(matches!(&error, LoadError::Missing { files, .. } if *files == [missing]), "{missing}: {error}");
    }
}

#[test]
fn files_that_fail_their_check_are_not_fetched_anew() {
    let folder = tempfile::tempdir().unwrap();
    for name in FILES {
        fs::write(folder.path().join(name), "not the model's").unwrap();
    }
    let error = refused(folder.path());
    assert!(matches!(&error, LoadError::Altered { .. }), "{error}");
}

#[test]
fn a_file_that_cannot_be_read_is_not_fetched_anew() {
    let folder = tempfile::tempdir().unwrap();
    for name in FILES {
        // A folder can be opened as a file is, and gives no bytes.
        fs::create_dir(folder.path().join(name)).unwrap();
    }
    let error = refused(folder.path());
    assert!(matches!(&error, LoadError::Unreadable { .. }), "{error}");
}
