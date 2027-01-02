//! What the model gives, by the model itself, and that it fetches nothing for it. These tests need the
//! model's three files and a Mac's graphics processor, so they are ignored unless they are asked for:
//! `FWD_TEST_QWEN3_FOLDER=<the folder of the files> cargo test -p fwd-search-qwen3 --features model -- --include-ignored`.
//! Asked for without the folder, each fails and says what it needs.
#![cfg(feature = "model")]

mod fetching;

use fetching::without_a_fetch;
use fwd_core::search_contract::modules::embedder::Embedder;
use fwd_core::search_contract::modules::vector::Vector;
use fwd_search_qwen3::{fingerprint, LoadError, Qwen3Embedder};
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock, PoisonError};
use std::{env, fs};

const FOLDER: &str = "FWD_TEST_QWEN3_FOLDER";

/// Two vectors of one text are taken for the same from this likeness on. The graphics processor adds in
/// another order for another batch, so the last places of the numbers may differ.
const THE_SAME: f32 = 0.9999;

const LANTERNS: &str = "Two of the lanterns on the quay were out at dusk, and no one wrote down which.";
const FERRY: &str = "The ferry leaves at seven in winter and at six in summer.";
const BELL: &str = "Whoever rings the bell";

/// The folder of the model's files, by its whole path, so that a link to one of them leads there from
/// anywhere.
fn folder() -> PathBuf {
    let Some(folder) = env::var_os(FOLDER) else {
        panic!("{FOLDER} is not set: it must name the folder of the model's files");
    };
    fs::canonicalize(&folder).unwrap_or_else(|error| panic!("{FOLDER} names {folder:?}: {error}"))
}

/// Gives `test` the model, which is loaded once for the tests of this file and used by one at a time.
/// Neither the load nor what the test asks of the model may fetch anything.
fn with_the_model(test: impl FnOnce(&mut Qwen3Embedder) + Send) {
    static MODEL: OnceLock<Mutex<Qwen3Embedder>> = OnceLock::new();
    let folder = folder();
    without_a_fetch(|| {
        let model = MODEL.get_or_init(|| Mutex::new(Qwen3Embedder::load(&folder).unwrap()));
        test(&mut model.lock().unwrap_or_else(PoisonError::into_inner));
    });
}

fn vector(numbers: Vec<f32>) -> Vector {
    Vector::of(numbers).unwrap().expect("numbers that are not all nothing")
}

fn vectors(model: &mut Qwen3Embedder, texts: &[&str]) -> Vec<Vector> {
    model.embed_records(texts).unwrap().into_iter().map(vector).collect()
}

/// The four likenesses that the model's publisher prints on its page, for two queries with the
/// instruction used there and two passages. They were made in 32 bits, and this crate runs the model in 16.
#[test]
#[ignore = "needs the folder of the model's files, which FWD_TEST_QWEN3_FOLDER names"]
fn the_model_gives_the_likenesses_its_publisher_prints() {
    with_the_model(|model| {
        let query = |asked: &str| {
            format!(
                "Instruct: Given a web search query, retrieve relevant passages that answer the query\nQuery:{asked}"
            )
        };
        let made = vectors(
            model,
            &[
                &query("What is the capital of China?"),
                &query("Explain gravity"),
                "The capital of China is Beijing.",
                "Gravity is a force that attracts two bodies towards each other. It gives weight to physical objects and is responsible for the movement of planets around the sun.",
            ],
        );
        for (query, passage, printed) in [(0, 2, 0.7646), (0, 3, 0.1414), (1, 2, 0.1355), (1, 3, 0.6000)] {
            let likeness = made[query].likeness(&made[passage]);
            assert!((likeness - printed).abs() < 0.0025, "{query} with {passage}: {likeness}, printed as {printed}");
        }
    });
}

/// The first eight of the numbers of three texts and of a query, as this model gave them when it was
/// chosen. Vectors are kept for long, and a fingerprint does not say which library made them. So when this
/// fails after an upgrade, vectors made before it cannot be compared with those made after.
#[test]
#[ignore = "needs the folder of the model's files, which FWD_TEST_QWEN3_FOLDER names"]
fn the_numbers_are_those_that_kept_vectors_were_made_with() {
    with_the_model(|model| {
        let mut made = model.embed_records(&[FERRY, BELL, LANTERNS]).unwrap();
        made.push(model.embed_query(FERRY).unwrap());
        let chosen_with = [
            [-0.0174, 0.0628, -0.0059, -0.0169, 0.0862, -0.0503, 0.0483, 0.0359],
            [-0.0251, -0.0051, -0.0130, -0.0262, 0.0354, -0.0105, -0.0118, 0.0420],
            [-0.0021, -0.0019, -0.0011, -0.0064, -0.0278, -0.0222, 0.0562, -0.0147],
            [0.0148, 0.0657, -0.0034, -0.0118, 0.0643, -0.0610, 0.0588, -0.0086],
        ];
        assert_eq!(made.len(), chosen_with.len());
        for (made, chosen_with) in made.iter().zip(chosen_with) {
            assert_eq!(made.len(), fingerprint().numbers);
            // Two vectors as alike as `THE_SAME` differ in one number by 0.0004, as a root mean square.
            let near = made.iter().zip(chosen_with).all(|(made, then): (&f32, f32)| (made - then).abs() < 0.0015);
            assert!(near, "{:?} now, {chosen_with:?} then", &made[..8]);
        }
    });
}

#[test]
#[ignore = "needs the folder of the model's files, which FWD_TEST_QWEN3_FOLDER names"]
fn a_batch_gives_each_text_the_numbers_it_has_by_itself() {
    with_the_model(|model| {
        // Texts of one length are run together, so the batch holds two of them, and others between.
        let texts = [LANTERNS, "One red lantern", FERRY, "Two old lanterns", BELL];
        let together = model.embed_records(&texts).unwrap();
        assert_eq!(together.len(), texts.len());
        for (text, numbers) in texts.iter().zip(together) {
            assert_eq!(numbers.len(), fingerprint().numbers);
            let alone = vectors(model, &[text]);
            let likeness = vector(numbers).likeness(&alone[0]);
            assert!(likeness > THE_SAME, "{text}: {likeness}");
        }
    });
}

#[test]
#[ignore = "needs the folder of the model's files, which FWD_TEST_QWEN3_FOLDER names"]
fn a_query_has_the_instruction_in_front_and_a_record_has_nothing() {
    with_the_model(|model| {
        let query = vector(model.embed_query(FERRY).unwrap());
        let instruction = "Instruct: Given a query, find the records of a project's tasks, decisions, questions, comments and intentions that bear on it\nQuery:";
        let records = vectors(model, &[FERRY, &format!("{instruction}{FERRY}")]);
        assert!(query.likeness(&records[0]) < 0.99, "the text by itself: {}", query.likeness(&records[0]));
        assert!(query.likeness(&records[1]) > THE_SAME, "with the instruction: {}", query.likeness(&records[1]));
    });
}

/// A diya lamp comes to three tokens, so a text of fewer than 2,000 characters can have more than the model
/// is given.
#[test]
#[ignore = "needs the folder of the model's files, which FWD_TEST_QWEN3_FOLDER names"]
fn a_text_with_too_many_tokens_is_cut_as_a_record_and_refused_as_a_query() {
    with_the_model(|model| {
        // With the one that the tokenizer puts at the end, 2,047 tokens. One more fits.
        let lamps = "\u{1fa94}".repeat(682);
        let made =
            vectors(model, &["1", "2", "11", "12"].map(|end| format!("{lamps}{end}")).each_ref().map(String::as_str));
        let (within, past) = (made[0].likeness(&made[1]), made[2].likeness(&made[3]));
        assert!(within < THE_SAME, "the last token that fits is read: {within}");
        assert!(past > THE_SAME, "the first that does not fit is not: {past}");

        let refused = model.embed_query(&lamps).unwrap_err().to_string();
        assert!(refused.contains("2048 at the most"), "{refused}");
        model.embed_query(&"\u{1fa94}".repeat(600)).unwrap();
    });
}

/// Beside two files that pass, each of the three is refused when it is another, and is not fetched anew.
#[test]
#[ignore = "needs the folder of the model's files, which FWD_TEST_QWEN3_FOLDER names"]
fn each_of_the_files_is_checked() {
    let files = folder();
    let names = ["config.json", "tokenizer.json", "model.safetensors"];
    for altered in names {
        let folder = tempfile::tempdir().unwrap();
        for name in names {
            let file = folder.path().join(name);
            match name == altered {
                true => fs::write(file, "not the model's").unwrap(),
                false => std::os::unix::fs::symlink(files.join(name), file).unwrap(),
            }
        }
        let error = without_a_fetch(|| Qwen3Embedder::load(folder.path()).err());
        assert!(matches!(&error, Some(LoadError::Altered { file, .. }) if file.ends_with(altered)), "{error:?}");
    }
}
