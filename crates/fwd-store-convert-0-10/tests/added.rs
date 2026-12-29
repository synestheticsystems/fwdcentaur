//! What a conversion adds, made from outside this crate by one that puts the public parts together itself.

use std::path::Path;

use fwd_store_convert_0_10::carry::c8df01cc::store::OldStore;
use fwd_store_convert_0_10::carry::c8df01cc::survey::Survey;
use fwd_store_convert_0_10::carry::translation::Translation;
use fwd_store_convert_0_10::fwd::commons::Minted;
use fwd_store_convert_0_10::fwd::former::holds::Holds;
use fwd_store_convert_0_10::fwd::former::kinds::Kinds;
use fwd_store_convert_0_10::fwd::former::own::Own;
use fwd_store_convert_0_10::fwd::plan::not_carried::NotCarried;
use fwd_store_convert_0_10::fwd::plan::plan;
use fwd_store_convert_0_10::fwd::{added, Conversion};

#[test]
fn what_is_added_can_be_made_from_outside_as_the_conversion_makes_it() {
    let store = Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/store-c8df01cc/migrated/store.sqlite");
    let survey = Survey::read(&OldStore::open(&store).unwrap()).unwrap();
    let minted = Minted::of_the_table().unwrap();
    // It succeeds, so nothing that the parts below refuse is passed over.
    let conversion = Conversion::of(&survey, &minted).unwrap();

    let own = Own::of(&survey.catalog).unwrap();
    let (not_carried, _) = NotCarried::of(&survey, &own, &minted);
    let (kinds, _) = Kinds::of(&survey, &minted, |record| !not_carried.contains(record));
    let (holds, _) = Holds::of(&survey, &own, &kinds);
    assert!(added::refused(&own, &kinds, &holds).is_empty());
    let translation = Translation::of(&survey, &plan(&survey, &own, &minted, &not_carried)).unwrap();
    let made = added::make(&own, &kinds, &holds, &translation, survey.latest_time().unwrap()).unwrap();

    assert!(!made.in_order.is_empty() && !made.in_any_order.is_empty());
    assert!(made == conversion.added);
}
