//! The model itself: how it is made from its files, and what it is given of a text.

use crate::load_error::LoadError;
use crate::model_files::{ModelFiles, REVISION};
use candle_core::{DType, Device};
use candle_metal_kernels::metal;
use candle_nn::VarBuilder;
use fastembed::{Qwen3Model, Qwen3TextEmbedding};
use fwd_core::search_contract::modules::embedder::{EmbedError, Embedder, Fingerprint};
use std::error::Error;
use std::path::Path;
use tokenizers::{EncodeOptions, Tokenizer};

const MODEL: &str = "Qwen/Qwen3-Embedding-0.6B";
const NUMBERS: usize = 1_024;

/// What the model is told in front of a query, in the form its publisher gives: what is searched for, in
/// one sentence. A record's text has nothing in front of it. The vectors of records do not depend on this,
/// so it is no part of the fingerprint.
const IN_FRONT_OF_A_QUERY: &str = "Instruct: Given a query, find the records of a project's tasks, decisions, questions, comments and intentions that bear on it\nQuery:";

/// How many tokens of a text the model is given at the most, with the one that the tokenizer puts at its
/// end. The model could read more, at a cost in memory that grows with the length.
///
/// A record's text that has more is cut here, and nothing says so. It is 2,000 characters at the most, which
/// fit as long as a character takes one token or less, as in any usual text. They do not fit where many of
/// them take two or three each, as some emoji do, and the characters of a script the tokenizer has no words
/// of. A query that has more is refused and never cut ([`whole_query`]).
const MOST_TOKENS: usize = 2_048;

/// The fingerprint of the model as this crate runs it. It is known without loading the model, so that
/// vectors at hand can be told from another model's.
///
/// The version of the library that runs the model, the 16 bits its weights are held in and [`MOST_TOKENS`]
/// each change a record's numbers and are not told here, so whoever changes one of them changes what this
/// says in the same commit.
pub fn fingerprint() -> Fingerprint {
    Fingerprint::of_model(MODEL, REVISION, NUMBERS)
}

/// Qwen3-Embedding-0.6B, loaded and ready. It holds about 1.5 GB for as long as it lives, and more while it
/// embeds a large batch.
pub struct Qwen3Embedder {
    model: Qwen3TextEmbedding,
    /// The one `model` has, by which a query is measured before the model is given it.
    tokenizer: Tokenizer,
    fingerprint: Fingerprint,
}

impl Qwen3Embedder {
    /// Loads the model from its files in `folder`, which are checked first. It opens the three by their
    /// names, and follows one that is a link, and it fetches nothing. For the moment that the weights are
    /// copied to the graphics processor it takes 2.4 GB.
    pub fn load(folder: &Path) -> Result<Qwen3Embedder, LoadError> {
        let files = ModelFiles::read(folder)?;
        let device = graphics_processor(&metal::Device::all())?;
        started(files, &device).map_err(LoadError::NotStarted)
    }

    fn embed(&self, texts: &[&str]) -> Result<Vec<Vec<f32>>, EmbedError> {
        self.model.embed(texts).map_err(|error| EmbedError::new(format!("{MODEL} gave no numbers")).caused_by(error))
    }
}

/// The first of the graphics processors that this machine has, which are `offered`. candle takes the first
/// without looking whether there is one, and panics on a machine that has none, as a virtual Mac may be.
fn graphics_processor(offered: &[metal::Device]) -> Result<Device, LoadError> {
    if offered.is_empty() {
        return Err(LoadError::NotStarted("this machine has no graphics processor that can run it".into()));
    }
    Device::new_metal(0).map_err(|error| LoadError::NotStarted(error.into()))
}

/// The model of `files`, on `device`.
fn started(files: ModelFiles, device: &Device) -> Result<Qwen3Embedder, Box<dyn Error + Send + Sync>> {
    let config = serde_json::from_slice(&files.config)?;
    let tokenizer = tokenizer(&files.tokenizer)?;
    // In the 16 bits the weights are published in. In 32 they would take twice the room.
    let weights = VarBuilder::from_slice_safetensors(&files.weights, DType::BF16, device)?;
    let model = Qwen3TextEmbedding::new(Qwen3Model::new(config, weights)?, tokenizer.clone());
    Ok(Qwen3Embedder { model, tokenizer, fingerprint: fingerprint() })
}

/// The tokenizer in `file`, set to cut a text at [`MOST_TOKENS`]. A loaded one cannot be set, so it is
/// written into the file's JSON first.
fn tokenizer(file: &[u8]) -> Result<Tokenizer, Box<dyn Error + Send + Sync>> {
    let mut json: serde_json::Value = serde_json::from_slice(file)?;
    json["truncation"] =
        serde_json::json!({"direction": "Right", "max_length": MOST_TOKENS, "strategy": "LongestFirst", "stride": 0});
    tokenizers::from_bytes(serde_json::to_vec(&json)?)
}

/// What the model is given of `query`, with the instruction in front. It is an error where that has more
/// tokens than the model is given, since a query cut short would be answered as if its last words were not
/// there, and nothing would tell the searcher.
fn whole_query(tokenizer: &Tokenizer, query: &str) -> Result<String, EmbedError> {
    let given = format!("{IN_FRONT_OF_A_QUERY}{query}");
    // Unpadded, as the model is given it, whatever the tokenizer's file says.
    let uncut = tokenizer
        .encode(given.as_str(), &EncodeOptions::default().without_truncation().without_padding())
        .wait()
        .map_err(|error| EmbedError::new("the query could not be split into tokens").caused_by(error))?;
    let tokens: usize = uncut.iter().map(|encoding| encoding.len()).sum();
    if tokens > MOST_TOKENS {
        return Err(EmbedError::new(format!(
            "the query comes to {tokens} tokens with the instruction in front of it, and the embedding model is given {MOST_TOKENS} at the most: ask with fewer words"
        )));
    }
    Ok(given)
}

impl Embedder for Qwen3Embedder {
    fn fingerprint(&self) -> &Fingerprint {
        &self.fingerprint
    }

    fn embed_records(&mut self, texts: &[&str]) -> Result<Vec<Vec<f32>>, EmbedError> {
        self.embed(texts)
    }

    fn embed_query(&mut self, query: &str) -> Result<Vec<f32>, EmbedError> {
        let lists = self.embed(&[&whole_query(&self.tokenizer, query)?])?;
        let [numbers] = <[Vec<f32>; 1]>::try_from(lists)
            .map_err(|lists| EmbedError::new(format!("{MODEL} gave {} lists of numbers for one query", lists.len())))?;
        Ok(numbers)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fetching::without_a_fetch;
    use fwd_core::search_contract::modules::embedded_text;

    #[test]
    fn the_fingerprint_names_the_model_its_revision_its_numbers_and_the_recipe_of_a_text() {
        let expected = Fingerprint {
            model: "Qwen/Qwen3-Embedding-0.6B".to_owned(),
            revision: "97b0c614be4d77ee51c0cef4e5f07c00f9eb65b3".to_owned(),
            numbers: 1_024,
            recipe: embedded_text::RECIPE,
        };
        assert_eq!(without_a_fetch(fingerprint), expected);
    }

    #[test]
    fn a_machine_without_a_graphics_processor_starts_no_model_and_says_why() {
        let Err(LoadError::NotStarted(cause)) = without_a_fetch(|| graphics_processor(&[])) else {
            panic!("a graphics processor was given where none is offered");
        };
        assert!(cause.to_string().contains("no graphics processor"), "{cause}");
    }

    /// The one word, beside the token at the end, that the vocabulary of [`a_token_a_word`] has.
    const ANY_OTHER: &str = "<any other>";

    /// A tokenizer to which each word is one token, set as the model's own is set. Like that one it puts a
    /// token of its own at the end. A word it does not know is `unknown` to it, and it pads as `padding` says.
    fn a_token_a_word(unknown: &str, padding: serde_json::Value) -> Tokenizer {
        let of = |sequence: &str| serde_json::json!({"Sequence": {"id": sequence, "type_id": 0}});
        let end = serde_json::json!({"SpecialToken": {"id": "<end>", "type_id": 0}});
        let file = serde_json::json!({
            "version": "1.0",
            "truncation": null,
            "padding": padding,
            "added_tokens": [],
            "normalizer": null,
            "pre_tokenizer": {"type": "WhitespaceSplit"},
            "post_processor": {
                "type": "TemplateProcessing",
                "single": [of("A"), end],
                "pair": [of("A"), of("B"), end],
                "special_tokens": {"<end>": {"id": "<end>", "ids": [1], "tokens": ["<end>"]}},
            },
            "decoder": null,
            "model": {"type": "WordLevel", "vocab": {ANY_OTHER: 0, "<end>": 1}, "unk_token": unknown},
        });
        without_a_fetch(|| tokenizer(file.to_string().as_bytes())).unwrap()
    }

    #[test]
    fn a_text_is_cut_when_it_has_one_token_more_than_the_most() {
        let tokenizer = a_token_a_word(ANY_OTHER, serde_json::Value::Null);
        let tokens_of_words = |words: usize| {
            let given = tokenizer.encode("lantern ".repeat(words), &EncodeOptions::default()).wait().unwrap();
            given[0].len()
        };
        // One of the 2,048 is the token at the end.
        assert_eq!([2_046, 2_047, 2_048, 5_000].map(tokens_of_words), [2_047, 2_048, 2_048, 2_048]);
    }

    #[test]
    fn a_query_is_refused_when_it_has_one_token_more_than_fit_behind_the_instruction() {
        let tokenizer = a_token_a_word(ANY_OTHER, serde_json::Value::Null);
        let given = |query: &str| without_a_fetch(|| whole_query(&tokenizer, query));
        // `Query:` and the query's first word are one word to this tokenizer, and the last token is the end's.
        let in_front = IN_FRONT_OF_A_QUERY.split_whitespace().count() - 1;
        let fits = 2_048 - 1 - in_front;
        let query = "lantern ".repeat(fits);
        assert_eq!(given(&query).unwrap(), format!("{IN_FRONT_OF_A_QUERY}{query}"));
        let refused = given(&"lantern ".repeat(fits + 1)).unwrap_err().to_string();
        assert!(refused.contains("2049 tokens") && refused.contains("2048 at the most"), "{refused}");
    }

    #[test]
    fn a_short_query_is_counted_without_what_the_tokenizer_would_pad_it_with() {
        let padding = serde_json::json!({
            "strategy": {"Fixed": 4_096},
            "direction": "Left",
            "pad_to_multiple_of": null,
            "pad_id": 1,
            "pad_type_id": 0,
            "pad_token": "<end>",
        });
        let tokenizer = a_token_a_word(ANY_OTHER, padding);
        let given = without_a_fetch(|| whole_query(&tokenizer, "lantern"));
        assert_eq!(given.unwrap(), format!("{IN_FRONT_OF_A_QUERY}lantern"));
    }

    #[test]
    fn a_query_that_the_tokenizer_refuses_is_an_error_with_the_tokenizers_own_as_its_source() {
        // What stands for a word it does not know is itself not in its vocabulary.
        let tokenizer = a_token_a_word("<missing>", serde_json::Value::Null);
        let refused = without_a_fetch(|| whole_query(&tokenizer, "lantern")).unwrap_err();
        assert_eq!(refused.to_string(), "the query could not be split into tokens");
        assert!(refused.source().is_some());
    }
}
