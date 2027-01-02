//! The table of vectors: what stands in it, and what becomes of the words while it is closed.

use super::*;
use crate::search_modules::embedding_model;
use fwd_core::search_contract::health::search_health::{TableState, WhyTableClosed};
use fwd_search::likeness::vector_table::{OpenedBy, VectorTable};

const OPEN: TableState = TableState { level: TableLevel::Open, reason: None };

fn closed(why: WhyTableClosed) -> TableState {
    TableState { level: TableLevel::Closed, reason: Some(why) }
}

async fn the_table_is(search: &SearchKeeping, wanted: TableState) {
    until(&format!("the table is {wanted:?}"), || search.stands().vectors == wanted).await;
}

/// This build has no model, and can give back no vector that it throws away.
#[tokio::test(flavor = "multi_thread")]
async fn every_vector_stands_whichever_model_made_it() -> Result<()> {
    let ruled = embedding_model();
    for made_by in [ruled.clone(), model("earlier", ruled.ordinal - 1), model("later", ruled.ordinal + 1)] {
        let harbour = Harbour::new().await?;
        let titles = ["Count the lanterns", "Mend the nets", "Coil the ropes"];
        let mut tasks = Vec::new();
        for title in titles {
            tasks.push((harbour.task(title).await?, title));
        }
        harbour.holds_vectors(&made_by, &tasks)?;
        let vectors = harbour.vectors()?;
        assert_eq!(vectors.len(), titles.len());
        let search = harbour.search();
        harbour.keeps(&search, harbour.reads_as_the_daemon());
        stand(&search, CURRENT).await;
        assert_eq!((search.stands().vectors, harbour.vectors()?), (OPEN, vectors), "{}", made_by.fingerprint);
    }
    Ok(())
}

/// What stands where the table is to be.
#[derive(Debug, Clone, Copy)]
enum Stands {
    OtherBytes,
    ANewerLayout,
    AnotherDatabase,
}

#[tokio::test(flavor = "multi_thread")]
async fn a_table_that_does_not_open_says_why_and_the_words_are_kept_without_it() -> Result<()> {
    for (stands, why) in [
        (Stands::OtherBytes, WhyTableClosed::Damaged),
        (Stands::ANewerLayout, WhyTableClosed::NewerLayout),
        (Stands::AnotherDatabase, WhyTableClosed::NotATable),
    ] {
        let harbour = Harbour::new().await?;
        let lanterns = harbour.task("Count the lanterns").await?;
        let path = harbour.paths().search_vectors_path();
        std::fs::create_dir_all(harbour.paths().search_dir())?;
        match stands {
            Stands::OtherBytes => std::fs::write(&path, "no database at all, ".repeat(100))?,
            Stands::ANewerLayout => {
                harbour.holds_vectors(&model("counts", 1), &[(lanterns, "Count the lanterns")])?;
                Connection::open(&path)?.pragma_update(None, "user_version", 1_000)?;
            }
            Stands::AnotherDatabase => {
                Connection::open(&path)?.execute_batch("CREATE TABLE boat (name TEXT)")?;
            }
        }
        let search = harbour.search();
        harbour.keeps(&search, harbour.reads_as_the_daemon());
        stand(&search, CURRENT).await;
        assert_eq!(search.stands().vectors, closed(why));
        let nets = harbour.task("Mend the nets").await?;
        found(&harbour, "nets", [nets]).await;
        assert_eq!((words(&search), harbour.holding("lanterns")?), (CURRENT, in_order([lanterns])), "{stands:?}");
    }
    Ok(())
}

/// Another process fills the table, and ends. A vector of a task that has moved meanwhile stands under its old project
/// until the table is open again.
#[tokio::test(flavor = "multi_thread")]
async fn a_table_that_was_closed_is_opened_again_and_a_sweep_brings_it_level() -> Result<()> {
    let harbour = Harbour::new().await?;
    let lanterns = harbour.task("Count the lanterns").await?;
    harbour.holds_vectors(&model("counts", 1), &[(lanterns, "Count the lanterns")])?;
    let level = harbour.vectors()?;
    let path = harbour.paths().search_vectors_path();
    let another = VectorTable::open(&path, &model("counts", 1), OpenedBy::ABuildWithTheModel);
    Connection::open(&path)?.execute("UPDATE vector SET project = 'elsewhere'", [])?;
    let (search, reads) = (harbour.search(), harbour.reads_as_the_daemon());
    let seen = Arc::clone(&reads.seen);
    harbour.keeps(&search, reads);
    stand(&search, CURRENT).await;
    assert_eq!((search.stands().vectors, sweeps(&seen)), (closed(WhyTableClosed::Held), 1));

    drop(another);
    the_table_is(&search, OPEN).await;
    until("the vector is under the project of its task", || harbour.vectors().is_ok_and(|held| held == level)).await;
    assert_eq!((words(&search), sweeps(&seen)), (CURRENT, 2));
    Ok(())
}

/// Each write of the table is refused from the first sweep on, or from after it. Once none is any more, the table takes
/// what it lacks.
#[tokio::test(flavor = "multi_thread")]
async fn a_table_that_fails_while_it_is_open_is_closed_and_the_words_stay_current() -> Result<()> {
    for from_the_first_sweep in [true, false] {
        let harbour = Harbour::new().await?;
        harbour.holds(&lacking("gone"))?;
        let lanterns = harbour.task("Count the lanterns").await?;
        harbour.holds_vectors(&model("counts", 1), &[(lanterns, "Count the lanterns")])?;
        let level = harbour.vectors()?;
        let moves_and_fails = || harbour.has_the_vectors_fail("UPDATE", "UPDATE vector SET project = 'elsewhere'");
        if from_the_first_sweep {
            moves_and_fails()?;
        }
        let search = harbour.search();
        harbour.keeps(&search, harbour.reads_as_the_daemon());
        stand(&search, CURRENT).await;
        if !from_the_first_sweep {
            assert_eq!(search.stands().vectors, OPEN);
            moves_and_fails()?;
            search.heard.hears(Tasks, [lanterns], false, 1);
        }
        the_table_is(&search, closed(WhyTableClosed::Failed)).await;
        assert_eq!((words(&search), search.stands().words.unreadable), (CURRENT, 0), "{from_the_first_sweep}");
        assert_eq!(harbour.holding("lanterns")?, in_order([lanterns]), "and what is gone was taken out");
        let nets = harbour.task("Mend the nets").await?;
        found(&harbour, "nets", [nets]).await;
        assert_eq!(words(&search), CURRENT);

        Connection::open(harbour.paths().search_vectors_path())?.execute_batch("DROP TRIGGER refused")?;
        until("the vector is under the project of its task", || harbour.vectors().is_ok_and(|held| held == level))
            .await;
        the_table_is(&search, OPEN).await;
    }
    Ok(())
}
