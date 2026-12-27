//! The key of a code anchor, which tells whether two anchors are on the same lines of the same content. It
//! is a hash of the id of the anchor's repository, among others, so it is made again for the new id.

use ankurah::Value as New;
use sha2::{Digest, Sha256};

use crate::carry::c8df01cc::shapes::{PropertyId, Value as Old};
use crate::carry::translation::plan::{ValuesAfter, WorkOut};
use crate::fwd::former::kinds::Kind;
use crate::fwd::former::own::Own;

const PREFIX: &str = "fwd-anchor:1:";

/// The property that holds an anchor's key.
pub const ANCHOR_KEY: &str = "anchor_key";

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum AnchorKeyError {
    #[error("the anchor has a key and no `{0}`, which its key is made of")]
    Lacks(&'static str),
    #[error("the anchor's key is not the one that its repository, path, content and lines give")]
    NotItsKey,
}

/// Works out the new value of a key, once the old one was found to be what the old values give: one that is
/// not was made by another rule than this.
pub fn made_again(own: &Own) -> Box<WorkOut> {
    let parts = Parts::of(own);
    Box::new(move |after| Ok(New::String(parts.made_again(after)?)))
}

/// The properties a key is made of, each none where the store does not define it.
struct Parts {
    key: Option<PropertyId>,
    repo: Option<PropertyId>,
    path: Option<PropertyId>,
    basis_blob: Option<PropertyId>,
    start_line: Option<PropertyId>,
    end_line: Option<PropertyId>,
    whole_file: Option<PropertyId>,
}

impl Parts {
    fn of(own: &Own) -> Self {
        let property = |name| own.property(Kind::CodeAnchor.component(), name).map(PropertyId::EntityId);
        Self {
            key: property(ANCHOR_KEY),
            repo: property("repo"),
            path: property("path"),
            basis_blob: property("basis_blob"),
            start_line: property("start_line"),
            end_line: property("end_line"),
            whole_file: property("whole_file"),
        }
    }

    fn made_again(&self, after: &ValuesAfter) -> Result<String, AnchorKeyError> {
        let old = |property: &Option<PropertyId>| property.and_then(|property| after.old.get(&property));
        let string = |property, name| match old(property) {
            Some(Old::String(string)) => Ok(string.as_str()),
            _ => Err(AnchorKeyError::Lacks(name)),
        };
        let number = |property, name| match old(property) {
            Some(Old::I64(number)) => Ok(*number),
            _ => Err(AnchorKeyError::Lacks(name)),
        };
        let (path, basis_blob) = (string(&self.path, "path")?, string(&self.basis_blob, "basis_blob")?);
        let lines = match old(&self.whole_file) {
            Some(Old::Bool(true)) => None,
            _ => Some((number(&self.start_line, "start_line")?, number(&self.end_line, "end_line")?)),
        };
        let (Some(Old::EntityId(old_repo)), Some(New::Ref(new_repo))) =
            (old(&self.repo), self.repo.and_then(|repo| after.new.get(&repo)))
        else {
            return Err(AnchorKeyError::Lacks("repo"));
        };
        if key(&old_repo.to_base64(), path, basis_blob, lines) != string(&self.key, ANCHOR_KEY)? {
            return Err(AnchorKeyError::NotItsKey);
        }
        Ok(key(&new_repo.to_base64(), path, basis_blob, lines))
    }
}

/// As fwd makes a key: each part after the first follows a zero byte. The lines of an anchor on a whole file
/// are empty, and so are the columns of every anchor.
fn key(repo: &str, path: &str, basis_blob: &str, lines: Option<(i64, i64)>) -> String {
    let lines = lines.map(|(start, end)| format!("{start}-{end}")).unwrap_or_default();
    let columns = "";
    let hash = Sha256::digest([repo, path, basis_blob, &lines, columns].join("\0"));
    PREFIX.chars().chain(hash.iter().flat_map(|byte| format!("{byte:02x}").into_bytes()).map(char::from)).collect()
}

#[cfg(test)]
mod tests;
