//! The six components that any record can carry, which the Commons minted after the revision fwd's old
//! stores were made with. No old store has their definitions, so the table of ids has no line for them,
//! and they are stated here as their mint files at the Commons' commit 0af4df6 state them.

use std::sync::LazyLock;

use crate::store::Id;

/// One of the six, with its one property.
pub struct GeneralComponent {
    /// Where the Commons keeps the three blocks that this repeats.
    pub mint_file: &'static str,
    pub label: &'static str,
    pub component: Id,
    pub property: Id,
    pub declaration: Id,
    pub name: &'static str,
    pub backend: &'static str,
    pub value_type: &'static str,
}

impl GeneralComponent {
    pub fn ids(&self) -> [Id; 3] {
        [self.component, self.property, self.declaration]
    }
}

pub static GENERAL: LazyLock<[GeneralComponent; 6]> = LazyLock::new(|| {
    [
        GeneralComponent {
            mint_file: "src/component/records/summary/title.evpack",
            label: "org.ankurah.commons.records.title",
            component: id("MGhbUXtYtR1tf3lNLmppQYQ3iDyOjbW4JFn_K31AeWo"),
            property: id("66NES7KRSFsenjrhcK0C89W5pS_u5kD0kSTKQCE7opE"),
            declaration: id("xSkO16li0mfgj0czUJLMXy_UNqOA-4YUIqu4bcbBY8A"),
            name: "title",
            backend: "lww",
            value_type: "string",
        },
        GeneralComponent {
            mint_file: "src/component/records/summary/description.evpack",
            label: "org.ankurah.commons.records.description",
            component: id("uG3l1QfPlhmi8jRmfDJxCdDogCt8kdf7ZaTAxC_Aiok"),
            property: id("8ctJCVlYjEivG_pmg4B2K2Ek-fjfCoCvGuuo7l6N_FE"),
            declaration: id("nLL9qbSBmqfu1Ha4FMR-sT2u7s7b4NEdTTgLDz7ALNE"),
            name: "description",
            backend: "yrs",
            value_type: "string",
        },
        GeneralComponent {
            mint_file: "src/component/records/purpose/reason.evpack",
            label: "org.ankurah.commons.records.reason",
            component: id("61SLegtSP7ZyaZCrS01XCZseD0iPuMFqd23xG6MP1qg"),
            property: id("6PqYRt3BZtBmU4g7IHPu4ibY8wabheZNn8JwqaZixEM"),
            declaration: id("nVe2JjyPcNc9YY1tYCx8RVgdjzc0mVoblTQfsY4T1E8"),
            name: "reason",
            backend: "yrs",
            value_type: "string",
        },
        GeneralComponent {
            mint_file: "src/component/records/purpose/acceptance_criteria.evpack",
            label: "org.ankurah.commons.records.acceptance_criteria",
            component: id("uzY55e-V3tXgnKUySaFYYU1UAIk_js_UIiTNTzLrgQk"),
            property: id("WJxLSEl1bKB53i-_XE7t-4E_N2Bu8d0UmK9U0OWwnJk"),
            declaration: id("3Q9qL-3etn3bfaIq2q7rRhNsnucTaSYWvNm760xXjak"),
            name: "criteria",
            backend: "yrs",
            value_type: "string",
        },
        GeneralComponent {
            mint_file: "src/component/records/ordering/priority.evpack",
            label: "org.ankurah.commons.records.priority",
            component: id("ZI5B6rKoYubJUN4hmRHtjFqo63uRKFdWnEo7NyNOSuw"),
            property: id("hnTF-C5uorpk5KErVjv4sp-ynlALIA-nav88CCHbnPs"),
            declaration: id("AxGM5n91F2LUC5bUx2gjnmaGbzGAtnvKE0VWBJ3AK4k"),
            name: "priority",
            backend: "lww",
            value_type: "i64",
        },
        GeneralComponent {
            mint_file: "src/component/records/annotation/labels.evpack",
            label: "org.ankurah.commons.records.labels",
            component: id("NUK8tJZxF7ZBK9Dft1U6hK-pVd9cmZBWKumnT9I2eak"),
            property: id("NfltyWgnrLlhdD9R6Jpshw7MyZ0DE-v0pSr6Y3JtG04"),
            declaration: id("te57_bB2ERS7N2s2B-AplngLRksTVYRxSgCZ1JketQI"),
            name: "labels",
            backend: "lww",
            value_type: "json",
        },
    ]
});

fn id(text: &str) -> Id {
    Id::from_text(text).expect("a mint file states ids")
}
