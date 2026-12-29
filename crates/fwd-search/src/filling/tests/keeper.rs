//! The daemon that a filling belongs to, as the search index names it.

use super::*;

#[test]
fn a_keeper_that_is_named_through_a_filling_is_read_by_a_search() -> Tested {
    let indexes = Indexes::new()?;
    let mut filling = indexes.filling()?;
    let searching = SearchIndex::open_read_only(&indexes.search_index())?;
    assert_eq!(searching.keeper()?, None);
    let keeper = Keeper { instance_id: "daemon-a".to_owned() };
    filling.name_keeper(&keeper)?;
    assert_eq!(searching.keeper()?, Some(keeper));
    Ok(())
}
