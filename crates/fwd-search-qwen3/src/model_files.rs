//! The model's files: which revision's they are, and the check that each is that revision's own.

use crate::load_error::LoadError;
use memmap2::MmapMut;
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{self, ErrorKind, Read};
use std::path::Path;

/// The revision of `Qwen/Qwen3-Embedding-0.6B` on Hugging Face whose files these are. It is part of the
/// model's fingerprint, so it changes together with the hashes below.
pub(crate) const REVISION: &str = "97b0c614be4d77ee51c0cef4e5f07c00f9eb65b3";

const CONFIG: PinnedFile =
    PinnedFile { name: "config.json", sha256: "b5bf1f51fc45be473a54718cef92448d90a1be001bf9b9a44b8c7f10a19feaa9" };
const TOKENIZER: PinnedFile =
    PinnedFile { name: "tokenizer.json", sha256: "def76fb086971c7867b829c23a26261e38d9d74e02139253b38aeb9df8b4b50a" };
const WEIGHTS: PinnedFile = PinnedFile {
    name: "model.safetensors",
    sha256: "0437e45c94563b09e13cb7a64478fc406947a93cb34a7e05870fc8dcd48e23fd",
};

/// The bytes of the three files, each checked.
///
/// They are read whole, the 1.2 GB of weights too, so that what was checked is what the model is made
/// from. A file mapped into memory could be written to between the two.
pub(crate) struct ModelFiles {
    pub config: MmapMut,
    pub tokenizer: MmapMut,
    pub weights: MmapMut,
}

impl ModelFiles {
    /// Reads the files in `folder`. It opens the three by their names, and follows one that is a link. All
    /// that are missing are told at once, before any is read.
    pub fn read(folder: &Path) -> Result<ModelFiles, LoadError> {
        let missing: Vec<_> =
            [CONFIG, TOKENIZER, WEIGHTS].iter().filter(|file| file.is_missing(folder)).map(|file| file.name).collect();
        if !missing.is_empty() {
            return Err(LoadError::Missing { folder: folder.to_owned(), files: missing });
        }
        Ok(ModelFiles {
            config: CONFIG.read(folder)?,
            tokenizer: TOKENIZER.read(folder)?,
            weights: WEIGHTS.read(folder)?,
        })
    }
}

/// A file by its name in the model's folder, with the SHA-256 of what it must hold.
struct PinnedFile {
    name: &'static str,
    sha256: &'static str,
}

impl PinnedFile {
    fn is_missing(&self, folder: &Path) -> bool {
        fs::metadata(folder.join(self.name)).is_err_and(|error| error.kind() == ErrorKind::NotFound)
    }

    /// What the file in `folder` holds, once it is seen to be what it must.
    fn read(&self, folder: &Path) -> Result<MmapMut, LoadError> {
        let file = folder.join(self.name);
        let bytes = match read_whole(&file) {
            Ok(bytes) => bytes,
            Err(source) => return Err(LoadError::Unreadable { file, source }),
        };
        let found = format!("{:x}", Sha256::digest(&bytes));
        if found != self.sha256 {
            return Err(LoadError::Altered { file, found, expected: self.sha256 });
        }
        Ok(bytes)
    }
}

/// The bytes of `file`, in memory that goes back to the system when they are let go. What a `Vec` of the
/// weights' size takes, macOS leaves with the process after the `Vec` is gone.
fn read_whole(file: &Path) -> io::Result<MmapMut> {
    let mut file = File::open(file)?;
    let size = file.metadata()?.len();
    let mut bytes = MmapMut::map_anon(size as usize).map_err(|error| {
        io::Error::new(error.kind(), format!("no memory could be had for its {size} bytes: {error}"))
    })?;
    file.read_exact(&mut bytes)?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fetching::without_a_fetch;

    /// A file that must hold `abc`, by the hash the standard itself gives for it.
    const ABC: PinnedFile =
        PinnedFile { name: "abc", sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad" };

    /// What reading `file` in `folder` gives.
    fn read(file: &PinnedFile, folder: &Path) -> Result<MmapMut, LoadError> {
        without_a_fetch(|| file.read(folder))
    }

    /// The error of reading the model's files in `folder`, which cannot be read as they stand.
    fn refused(folder: &Path) -> LoadError {
        without_a_fetch(|| ModelFiles::read(folder).err()).expect("no made-up file passes for the model's")
    }

    #[test]
    fn every_file_that_is_missing_is_named_before_any_is_checked() {
        let folder = tempfile::tempdir().unwrap();
        let all = ["config.json", "tokenizer.json", "model.safetensors"];
        for nowhere in [folder.path(), &folder.path().join("never-made")] {
            assert!(matches!(refused(nowhere), LoadError::Missing { files, .. } if files == all));
        }
        fs::write(folder.path().join("tokenizer.json"), "not the model's").unwrap();
        let error = refused(folder.path());
        assert!(matches!(&error, LoadError::Missing { files, .. } if *files == ["config.json", "model.safetensors"]));
        assert!(error.to_string().ends_with("lacks config.json, model.safetensors"), "{error}");
    }

    #[test]
    fn a_file_is_given_back_only_when_it_holds_what_it_must() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("abc");
        fs::write(&file, "abc").unwrap();
        assert_eq!(read(&ABC, folder.path()).unwrap()[..], *b"abc");
        for other in ["abd", "ab", "abcd", ""] {
            fs::write(&file, other).unwrap();
            let error = read(&ABC, folder.path()).unwrap_err();
            assert!(matches!(&error, LoadError::Altered { file: named, .. } if *named == file), "{other}: {error}");
        }
    }

    #[test]
    fn each_of_the_models_files_is_refused_by_itself_when_it_is_another() {
        let folder = tempfile::tempdir().unwrap();
        for pinned in [CONFIG, TOKENIZER, WEIGHTS] {
            let file = folder.path().join(pinned.name);
            fs::write(&file, "not the model's").unwrap();
            let error = read(&pinned, folder.path()).unwrap_err();
            assert!(matches!(&error, LoadError::Altered { file: named, .. } if *named == file), "{error}");
        }
    }

    #[test]
    fn a_file_that_is_there_and_cannot_be_read_is_not_called_missing() {
        let folder = tempfile::tempdir().unwrap();
        for name in ["config.json", "tokenizer.json", "model.safetensors"] {
            fs::create_dir(folder.path().join(name)).unwrap();
        }
        assert!(matches!(refused(folder.path()), LoadError::Unreadable { .. }));
    }

    #[test]
    fn a_file_too_large_for_the_memory_there_is_says_that_and_not_that_it_cannot_be_read() {
        let folder = tempfile::tempdir().unwrap();
        // It takes no room on the disk, and more addresses than a process has.
        File::create(folder.path().join("abc")).unwrap().set_len(1 << 50).unwrap();
        let LoadError::Unreadable { source, .. } = read(&ABC, folder.path()).unwrap_err() else {
            panic!("a file of a petabyte was read");
        };
        assert!(source.to_string().starts_with("no memory could be had for its 1125899906842624 bytes"), "{source}");
    }
}
