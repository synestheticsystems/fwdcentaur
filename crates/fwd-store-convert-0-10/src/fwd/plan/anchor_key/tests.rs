use fwd_core::anchoring;
use fwd_core::model::CodeAnchorView;
use fwd_core::ops;

use super::*;
use crate::carry::c8df01cc::shapes::Id32;
use crate::carry::translation::CannotCarry;
use crate::fwd::Refusal;
use crate::testing::converted::{through_fwd, FIXTURE, UNMARKED};
use crate::testing::made_store::{id, number, string, Given, MadeStore};

/// An anchor on these lines of the fixture's repository, with this key.
fn anchor(store: &mut MadeStore, key: &str, others: &[Given]) -> Id32 {
    let (project, repo) = (store.project, store.first_in("git.repository"));
    let values = [
        ("codeanchor.project", id(project)),
        ("codeanchor.repo", id(repo)),
        ("codeanchor.path", string("tides.txt")),
        ("codeanchor.anchor_key", string(key)),
        ("codeanchor.start_line", number(2)),
        ("codeanchor.end_line", number(3)),
    ];
    store.record(&["codeanchor"], &[values.as_slice(), others].concat(), &[])
}

fn hash(parts: &str) -> String {
    let bytes = Sha256::digest(parts);
    PREFIX.to_owned() + &bytes.iter().map(|byte| format!("{byte:02x}")).collect::<String>()
}

#[test]
fn a_key_is_made_again_for_the_repositorys_new_id_and_a_whole_files_has_no_lines() {
    let mut store = MadeStore::new();
    let repo = store.first_in("git.repository");
    let basis = ("codeanchor.basis_blob", string("b10b"));
    let whole = ("codeanchor.whole_file", Some(Old::Bool(true)));
    let lines = anchor(&mut store, &hash(&format!("{repo}\0tides.txt\0b10b\02-3\0")), std::slice::from_ref(&basis));
    let file = anchor(&mut store, &hash(&format!("{repo}\0tides.txt\0b10b\0\0")), &[basis, whole]);
    let translation = store.converted().translation;
    let PropertyId::EntityId(key) = store.property("codeanchor.anchor_key") else { unreachable!() };
    let key = ankurah::PropertyId::EntityId(translation.record_ids[&key]);
    let repo = translation.record_ids[&repo].to_base64();
    for (anchor, lines) in [(lines, "2-3"), (file, "")] {
        let carried = translation.records.iter().find(|record| record.old == anchor).unwrap();
        let expected = hash(&format!("{repo}\0tides.txt\0b10b\0{lines}\0"));
        assert_eq!(carried.present().value(&key), Some(&New::String(expected)));
    }
}

#[test]
fn a_key_that_the_rule_does_not_give_and_one_without_a_part_are_refused() {
    let basis = ("codeanchor.basis_blob", string("b10b"));
    for (others, expected) in
        [(vec![basis], AnchorKeyError::NotItsKey), (Vec::new(), AnchorKeyError::Lacks("basis_blob"))]
    {
        let mut store = MadeStore::new();
        let of = anchor(&mut store, &hash("another"), &others);
        let refusal = store.refusal();
        let Refusal::Carrying(refused) = &refusal else { panic!("{refusal}") };
        let CannotCarry::NotWorkedOut { error, .. } = &refused.refusal else { panic!("{refusal}") };
        assert_eq!((refused.record, error.downcast_ref()), (of, Some(&expected)));
    }
}

/// fwd looks a highlight up by its key before it makes one, so that a key it would not give makes a second
/// highlight of the same lines.
#[test]
fn every_converted_anchor_has_the_key_that_fwd_gives_its_lines() {
    for (converted, anchors) in [(&FIXTURE, 5), (&UNMARKED, 1)] {
        let kept = through_fwd(&converted.store(), |projects| async move {
            let mut kept = Vec::new();
            for project in &projects {
                for anchor in project.all::<CodeAnchorView>().await.unwrap() {
                    let [repo, path] = [anchor.repo().unwrap().to_base64(), anchor.path().unwrap()];
                    let basis = anchor.basis_blob().unwrap().unwrap();
                    let key = anchoring::anchor_key(&repo, &path, &basis, ops::lines_of(&anchor).unwrap());
                    kept.push((anchor.anchor_key().unwrap(), Some(key)));
                }
            }
            kept
        });
        assert_eq!(kept.len(), anchors);
        assert!(kept.iter().all(|(has, given)| has == given), "{kept:?}");
    }
}
