use super::*;

/// The encodings that revision's own tests pin (`proto/src/author.rs:46-56`,
/// `core-types/src/model_id.rs:187-204`, `core-types/src/property_id.rs:175-189`,
/// `proto/src/data.rs:753-768`).
#[test]
fn variants_are_numbered_as_that_revision_numbers_them() {
    let id = Id32([7; 32]);
    let with = |tag: u32, rest: &[u8]| [tag.to_le_bytes().as_slice(), rest].concat();
    assert_eq!(bincode::serialize(&AuthorId::Id(id)).unwrap(), with(0, &id.0));
    assert_eq!(bincode::serialize(&AuthorId::Root).unwrap(), with(1, &[]));
    assert_eq!(bincode::serialize(&AuthorId::Unknown).unwrap(), with(2, &[]));

    assert_eq!(bincode::serialize(&ModelId::EntityId(id)).unwrap(), with(0, &id.0));
    for (ordinal, model) in [SystemModel::System, SystemModel::Model, SystemModel::Property, SystemModel::ModelProperty]
        .into_iter()
        .enumerate()
    {
        assert_eq!(bincode::serialize(&ModelId::System(model)).unwrap(), with(1, &(ordinal as u32).to_le_bytes()));
    }

    assert_eq!(bincode::serialize(&PropertyId::Id).unwrap(), with(0, &[]));
    assert_eq!(bincode::serialize(&PropertyId::EntityId(id)).unwrap(), with(1, &id.0));
    for (ordinal, property) in SystemProperty::ALL.into_iter().enumerate() {
        assert_eq!(
            bincode::serialize(&PropertyId::System(property)).unwrap(),
            with(2, &(ordinal as u32).to_le_bytes())
        );
    }

    let backend = bincode::serialize(&Operation::Backend {
        backend: "lww".into(),
        operations: vec![BackendOperation { diff: vec![7] }],
    })
    .unwrap();
    assert_eq!(&backend[..4], [0, 0, 0, 0]);
    let membership =
        bincode::serialize(&Operation::Membership(Membership::Add(ModelId::System(SystemModel::Model)))).unwrap();
    assert_eq!(&membership[..8], [1, 0, 0, 0, 0, 0, 0, 0]);

    let mut reference = 6u32.to_le_bytes().to_vec();
    reference.extend_from_slice(&id.0);
    assert_eq!(bincode::serialize(&Value::EntityId(id)).unwrap(), reference);
}

#[test]
fn property_ids_parse_back_from_their_spelling() {
    let mut cases = vec![PropertyId::Id, PropertyId::EntityId(Id32([9; 32]))];
    cases.extend(SystemProperty::ALL.map(PropertyId::System));
    for property in cases {
        assert_eq!(PropertyId::parse(&property.to_string()).unwrap(), property);
    }
    assert!(PropertyId::parse("title").is_err());
}

#[test]
fn trailing_bytes_are_refused() {
    let mut bytes = bincode::serialize(&AuthorId::Unknown).unwrap();
    assert!(decode_exact::<AuthorId>("an author", &bytes).is_ok());
    bytes.push(0);
    assert!(matches!(decode_exact::<AuthorId>("an author", &bytes), Err(ShapeError::NotExact { .. })));
}

#[test]
fn an_id_and_a_clock_are_read_in_the_one_spelling_ankurah_writes() {
    // The last character of an id holds two bits that belong to no byte: `B` there spells the bytes `A` does.
    let id = Id32([0; 32]).to_base64();
    let second = format!("{}B", &id[..42]);
    assert!(Id32::from_base64(&id).is_ok());
    assert!(matches!(Id32::from_base64(&second), Err(ShapeError::Id(_))));
    assert!(matches!(Id32::from_base64(&id[..40]), Err(ShapeError::Id(_))));

    let higher = Id32([1; 32]).to_base64();
    assert!(Clock::from_json(&format!(r#"[[1,"{id}"],[2,"{higher}"]]"#)).is_ok());
    let refused = |text: String| Clock::from_json(&text).unwrap_err();
    assert!(matches!(refused(format!(r#"[[2,"{higher}"],[1,"{id}"]]"#)), ShapeError::ClockOrder(_)));
    assert!(matches!(refused(format!(r#"[[0,"{id}"]]"#)), ShapeError::ClockGeneration(_)));
    assert!(matches!(refused(format!(r#"[[1, "{id}"]]"#)), ShapeError::ClockSpelling(_)));
    assert!(matches!(refused("[[1]]".into()), ShapeError::Clock { .. }));
}
