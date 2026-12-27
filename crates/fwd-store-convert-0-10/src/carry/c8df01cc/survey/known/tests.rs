use super::*;
use crate::carry::c8df01cc::made::Made;
use crate::carry::c8df01cc::shapes::SystemModel;
use crate::testing::fixture;

fn node_made(label: &str) -> ComponentName {
    ComponentName::NodeMade(label.into())
}

/// The component labelled `label` that was minted.
fn minted(survey: &Survey, label: &str) -> ComponentName {
    let minted = |id: &Id32| !survey.catalog.models[id].node_made && survey.catalog.models[id].label == label;
    ComponentName::Minted(*survey.catalog.models.keys().find(|id| minted(id)).unwrap())
}

/// What covers the fixture's stores, but for what a test takes out of it.
fn known(survey: &Survey) -> Known {
    use SystemModel::*;
    let mut components = BTreeSet::from([System, Model, Property, ModelProperty].map(ComponentName::BuiltIn));
    components.extend(
        [
            "codeanchor",
            "decision",
            "formerid",
            "intention-graph.intention",
            "message",
            "migrated",
            "notification",
            "placement",
            "principal",
            "project",
            "records.attribution",
            "records.closure",
            "records.creation",
            "records.last_edit",
            "relation",
            "repo",
            "scope",
            "sessionconversation",
            "task",
        ]
        .map(node_made),
    );
    let marks = ["cognition.intention", "git.repository", "text.quotation"].map(|label| minted(survey, label));
    components.extend(marks.clone());
    let others = ["graph.edge_kind", "records.attribution", "records.closed", "records.created", "records.edited"];
    components.extend(others.map(|label| minted(survey, label)));
    let words = |component, property: &str, words: &[&str]| FixedWords {
        component,
        property: property.into(),
        words: words.iter().map(|word| word.to_string()).collect(),
    };
    let words = vec![
        words(node_made("principal"), "agent_role", &["lead", "triage", "implementer", "reviewer"]),
        words(minted(survey, "records.closed"), "outcome", &["fulfilled", "withdrawn"]),
    ];
    let placed = PlacedKinds { by: node_made("placement"), marks: marks.into() };
    Known { components, words, placed }
}

fn unknown_of(survey: &Survey, known: &Known) -> Vec<Unknown> {
    survey.require_known(known).map_err(|unknown| unknown.0).expect_err("something that is not known")
}

/// The first record of `component`, in the order the store first wrote them.
fn first_in(survey: &Survey, component: &ComponentName) -> Id32 {
    let is_in = |record: &&super::super::Record| {
        record.memberships.iter().any(|member| survey.catalog.component_name(member) == *component)
    };
    survey.records.iter().find(is_in).unwrap().id
}

#[test]
fn a_store_whose_every_component_word_and_placed_kind_is_given_is_read() {
    let survey = fixture::survey("migrated");
    survey.require_known(&known(&survey)).unwrap();
}

#[test]
fn a_record_in_a_component_that_is_not_given_is_refused_with_its_name_and_the_count_of_its_records() {
    let survey = fixture::survey("migrated");
    let left_out = [
        (node_made("relation"), "relation", 47),
        // Minted and made by a node under one label: each is known by itself.
        (minted(&survey, "records.attribution"), "records.attribution", 8),
        (node_made("records.attribution"), "records.attribution", 2),
        (ComponentName::BuiltIn(SystemModel::System), "system:System", 1),
    ];
    for (component, label, count) in left_out {
        let mut known = known(&survey);
        assert!(known.components.remove(&component));
        let unknown = unknown_of(&survey, &known);
        let [Unknown::Component { component: named, records, first }] = unknown.as_slice() else {
            panic!("{component:?}: {unknown:?}")
        };
        assert!(named.starts_with(label), "{named} for {component:?}");
        assert_eq!((*records, *first), (count, first_in(&survey, &component)), "{component:?}");
    }
}

#[test]
fn a_record_in_a_component_without_a_definition_is_refused() {
    let mut made = Made::with_a_root();
    let absent = Id32([9; 32]);
    let record = made.record(&[ModelId::EntityId(absent)], &[]);
    let survey = made.survey().unwrap();
    let known = Known {
        components: BTreeSet::from([ComponentName::BuiltIn(SystemModel::System)]),
        words: Vec::new(),
        placed: PlacedKinds { by: node_made("place"), marks: BTreeSet::new() },
    };
    let component = format!("no definition ({})", &absent.to_base64()[..8]);
    assert_eq!(unknown_of(&survey, &known), [Unknown::Component { component, records: 1, first: record }]);
}

#[test]
fn a_word_that_is_not_given_is_refused_with_its_property_and_the_count_of_the_records_that_have_it() {
    let survey = fixture::survey("migrated");
    let mut known = known(&survey);
    known.words[0].words.remove("implementer");
    known.words[1].words.remove("fulfilled");
    let unknown = unknown_of(&survey, &known);
    let [Unknown::Word { property: role, word: implementer, records: 3, .. }, Unknown::Word { property: outcome, word: fulfilled, records: 2, .. }] =
        unknown.as_slice()
    else {
        panic!("{unknown:?}")
    };
    assert_eq!((implementer.as_str(), fulfilled.as_str()), ("implementer", "fulfilled"));
    assert!(role.starts_with("principal.agent_role ("), "{role}");
    assert!(outcome.starts_with("records.closed.outcome ("), "{outcome}");
}

#[test]
fn a_word_that_earlier_events_alone_hold_is_listed_and_refuses_nothing() {
    let survey = fixture::survey("migrated");
    let known = known(&survey);
    let role = survey.catalog.properties_named(&node_made("principal"), "agent_role").next().unwrap();
    let words = survey.words_of(&role);
    let present: Vec<(&str, usize)> = words.present.iter().map(|(word, held)| (word.as_str(), held.records)).collect();
    assert_eq!(present, [("implementer", 3), ("lead", 1), ("reviewer", 2), ("triage", 1)]);
    assert_eq!(words.in_earlier_events_alone, BTreeMap::from([("supervisor".to_owned(), 2)]));
    assert!(!known.words[0].words.contains("supervisor"));
    survey.require_known(&known).unwrap();
}

#[test]
fn the_store_that_was_not_migrated_is_refused_for_a_role_and_for_intentions_of_an_older_shape() {
    let survey = fixture::survey("unmigrated");
    let unknown = unknown_of(&survey, &known(&survey));
    let [Unknown::Word { word, records: 2, .. }, Unknown::PlacedOfNoKind { records: 3, first, .. }] =
        unknown.as_slice()
    else {
        panic!("{unknown:?}")
    };
    assert_eq!(word, "supervisor");
    assert_eq!(*first, first_in(&survey, &node_made("intention-graph.intention")));
}

/// A store with one component that places records and two that say of which kind a placed one is.
struct Placing {
    made: Made,
    place: ModelId,
    marks: [ModelId; 2],
}

impl Placing {
    fn new() -> Self {
        let mut made = Made::with_a_root();
        let (place, _) = made.component("place", "where");
        let marks = ["one", "other"].map(|label| made.component(label, "said").0);
        Self { made, place, marks }
    }

    fn unknown(&self) -> Result<(), Vec<Unknown>> {
        use SystemModel::*;
        let mut components = BTreeSet::from([System, Model, Property, ModelProperty].map(ComponentName::BuiltIn));
        let marks = BTreeSet::from(["one", "other"].map(node_made));
        components.extend(marks.clone());
        components.insert(node_made("place"));
        let placed = PlacedKinds { by: node_made("place"), marks };
        let known = Known { components, words: Vec::new(), placed };
        self.made.survey().unwrap().require_known(&known).map_err(|unknown| unknown.0)
    }
}

#[test]
fn a_placed_record_with_exactly_one_mark_is_read_and_so_is_one_that_no_placement_places() {
    let mut placing = Placing::new();
    let (place, [one, other]) = (placing.place, placing.marks);
    placing.made.record(&[place, one], &[]);
    // Given its mark by a later event than its creation.
    let later = placing.made.record(&[place], &[]);
    placing.made.update(later, &[other], &[]);
    placing.made.record(&[one, other], &[]);
    assert_eq!(placing.unknown(), Ok(()));
}

#[test]
fn placed_records_with_no_mark_are_refused_with_their_count() {
    let mut placing = Placing::new();
    let first = placing.made.record(&[placing.place], &[]);
    placing.made.record(&[placing.place], &[]);
    let unknown = Unknown::PlacedOfNoKind { by: node_made("place"), records: 2, first };
    assert!(unknown.to_string().starts_with("2 record(s) that the component place places carry no component "));
    assert_eq!(placing.unknown(), Err(vec![unknown]));
}

#[test]
fn a_placed_record_with_two_marks_is_refused() {
    let mut placing = Placing::new();
    let (place, [one, other]) = (placing.place, placing.marks);
    placing.made.record(&[place, one], &[]);
    let first = placing.made.record(&[place, one, other], &[]);
    let unknown = Unknown::PlacedOfSeveralKinds { by: node_made("place"), records: 1, first };
    assert!(unknown.to_string().starts_with("1 record(s) that the component place places carry the components "));
    assert_eq!(placing.unknown(), Err(vec![unknown]));
}

#[test]
fn a_value_that_is_no_string_is_no_word() {
    let mut made = Made::with_a_root();
    let (kind, state) = made.component("kind", "state");
    let first = made.record(&[kind], &[(state, Some(Value::I64(3)))]);
    // A cleared value is no word, and none was given.
    made.record(&[kind], &[(state, None)]);
    let survey = made.survey().unwrap();
    use SystemModel::*;
    let mut components = BTreeSet::from([System, Model, Property, ModelProperty].map(ComponentName::BuiltIn));
    components.insert(node_made("kind"));
    let words = vec![FixedWords { component: node_made("kind"), property: "state".into(), words: BTreeSet::new() }];
    let placed = PlacedKinds { by: node_made("place"), marks: BTreeSet::new() };
    let unknown = unknown_of(&survey, &Known { components, words, placed });
    let property = survey.catalog.property_label(&state);
    assert_eq!(unknown, [Unknown::Word { property, word: "I64(3)".into(), records: 1, first }]);
}
