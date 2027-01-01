//! How an unattended display comes back by itself. Nobody stands at it to load its page again, so the
//! page does that whenever starting over is the way on: an opening that fails or takes too long, a
//! connection that came back, and one that stays away although the server answers. It loads itself
//! again only once the server gives the page, since a load that fails leaves nothing of fwd on the
//! screen to try another. A display loses its pairing only when the server refuses its token.
//!
//! What the page does for all that is a [`Page`]; here is when it does it.

use super::pairing::Pairing;
use crate::cloud_api::{ApiFailure, SocketTicket};
use futures::future::{select, Either};
use std::future::Future;
use std::pin::{pin, Pin};

/// How long an opening may take: the configuration, the ticket, the connection and the graph, without
/// the time a person takes to approve the pairing. Each request among them gives up by itself after
/// twenty seconds (`http`), and the connector tries the socket at least every ten, so an opening still
/// short of its graph after this long has had several tries at each and waits for something that
/// does not come.
const OPENING_LIMIT_MS: i32 = 2 * 60_000;
/// How long an open display leaves it to the connector to get its connection back before it asks the
/// server for a ticket again. The connector tries some twenty times meanwhile, so that a restarted
/// router or a server that gave way to a new one is back without it, and a display whose ticket is no
/// longer good still stands idle for minutes only.
const OUTAGE_LIMIT_MS: i32 = 3 * 60_000;
/// How long a display waits before it tries again what failed, at first and at most. The first lets a
/// person read why; the last is how long a display may stay away once the server is back.
const FIRST_WAIT_MS: i32 = 10_000;
const LONGEST_WAIT_MS: i32 = 2 * 60_000;

/// What the display's page does when it is told to.
pub trait Page {
    /// Where the server is, and what to show of the project.
    type Configuration;

    async fn sleep(&self, ms: i32);
    /// Loads the configuration, however often it takes.
    async fn configure(&self) -> Self::Configuration;
    /// The pairing the display keeps, if it is paired.
    fn kept_pairing(&self) -> Option<Pairing>;
    /// Shows codes until a person approves one, however long that takes, and keeps the pairing.
    async fn pair(&self, configuration: &Self::Configuration) -> Result<Pairing, String>;
    fn forget_pairing(&self);
    /// Asks the server for a ticket with the pairing's token.
    async fn ticket(&self, configuration: &Self::Configuration, pairing: &Pairing) -> Result<SocketTicket, ApiFailure>;
    /// Connects with `ticket` and opens the project's graph, however long the connection takes.
    async fn open_graph(
        &self,
        configuration: &Self::Configuration,
        pairing: &Pairing,
        ticket: SocketTicket,
    ) -> Result<(), String>;
    /// Returns once the connection is up, or once it is down.
    async fn connection(&self, up: bool);
    /// Says why there is no graph, on a screen that shows none.
    fn say(&self, trouble: String);
    /// How many openings have failed since the last one that did not, counted across loads.
    fn failed_openings(&self) -> u32;
    fn count_failed_openings(&self, failed: u32);
    /// Whether the server gives this page now.
    async fn is_served(&self) -> bool;
    /// Loads the page again, which ends this one.
    fn reload(&self);
}

/// Why an opening ended without a graph.
enum NotOpened {
    /// The server refused the token of the display's pairing.
    Refused,
    /// Anything else, in a sentence for whoever looks at the display.
    Failed(String),
}

/// Runs the display from the load of its page to the next: opens the project, and loads the page again
/// when that fails, or when the open display is to start over.
pub async fn keep_showing(page: &impl Page) {
    let mut waits = Waits::after(0);
    match open(page).await {
        Ok((configuration, pairing)) => {
            page.count_failed_openings(0);
            until_to_start_over(page, &configuration, &pairing).await;
        }
        Err(NotOpened::Refused) => {
            page.say("The server no longer accepts this wallboard's pairing. A new code follows.".into());
            page.forget_pairing();
        }
        Err(NotOpened::Failed(why)) => {
            page.say(why);
            let failed = page.failed_openings();
            page.count_failed_openings(failed.saturating_add(1));
            waits = Waits::after(failed);
            page.sleep(waits.next()).await;
        }
    }
    while !page.is_served().await {
        page.say("Waiting for the server. The wallboard tries again by itself.".into());
        page.sleep(waits.next()).await;
    }
    page.reload();
}

/// Opens the project, pairing first when the display keeps no pairing, and gives what it opened it
/// with. A display that had to be paired has the whole limit from then on.
async fn open<P: Page>(page: &P) -> Result<(P::Configuration, Pairing), NotOpened> {
    let mut limit = pin!(page.sleep(OPENING_LIMIT_MS));
    let configuration = within(limit.as_mut(), page.configure()).await?;
    let pairing = match page.kept_pairing() {
        Some(pairing) => pairing,
        None => {
            let pairing = page.pair(&configuration).await.map_err(NotOpened::Failed)?;
            limit.set(page.sleep(OPENING_LIMIT_MS));
            pairing
        }
    };
    within(limit, connect(page, &configuration, &pairing)).await??;
    Ok((configuration, pairing))
}

async fn connect<P: Page>(page: &P, configuration: &P::Configuration, pairing: &Pairing) -> Result<(), NotOpened> {
    let ticket = page.ticket(configuration, pairing).await.map_err(|failure| {
        if failure.refuses_credential() {
            return NotOpened::Refused;
        }
        NotOpened::Failed(format!("The server did not let the wallboard connect: {failure}"))
    })?;
    page.open_graph(configuration, pairing, ticket).await.map_err(NotOpened::Failed)
}

/// What `step` gives, unless `limit` ends first: then the step is given up.
async fn within<T>(limit: Pin<&mut impl Future<Output = ()>>, step: impl Future<Output = T>) -> Result<T, NotOpened> {
    match select(pin!(step), limit).await {
        Either::Left((given, _)) => Ok(given),
        Either::Right(((), _)) => Err(NotOpened::Failed(format!(
            "The project did not open within {} minutes. The wallboard tries again by itself.",
            OPENING_LIMIT_MS / 60_000
        ))),
    }
}

/// Returns when the open display is to start over: once its connection has dropped and come back, or
/// once it has stayed away for [`OUTAGE_LIMIT_MS`] and the server answers a request for a ticket all
/// the same.
///
/// A connection that came back is not enough to go on with. The server may have come back on a newer
/// build, whose page nobody is there to ask for, and a live query that it never answers as the connector
/// asks again stays as it was with nothing to tell of it. A live query that ended with an error is not
/// among the reasons: the page asks again for that by itself (`kept_query.rs`). The server's load
/// balancer ends every socket hourly, so a fresh page, which takes a new ticket too, comes at least that
/// often. A connection that stays away from a server that answers
/// has a ticket or an address that is no longer good, which the connector keeps for its life.
async fn until_to_start_over<P: Page>(page: &P, configuration: &P::Configuration, pairing: &Pairing) {
    page.connection(false).await;
    let outlasted = async {
        page.sleep(OUTAGE_LIMIT_MS).await;
        let mut waits = Waits::after(0);
        loop {
            match page.ticket(configuration, pairing).await {
                Ok(_) => return,
                Err(failure) if failure.refuses_credential() => return page.forget_pairing(),
                // The screen says already that the display is offline, and a server out of reach says
                // nothing about the pairing.
                Err(_) => page.sleep(waits.next()).await,
            }
        }
    };
    select(pin!(page.connection(true)), pin!(outlasted)).await;
}

/// The waits between tries, each twice the one before up to [`LONGEST_WAIT_MS`].
struct Waits {
    next_ms: i32,
}

impl Waits {
    /// The waits that follow `failed` tries that failed already.
    fn after(failed: u32) -> Waits {
        let mut waits = Waits { next_ms: FIRST_WAIT_MS };
        for _ in 0..failed {
            if waits.next() == LONGEST_WAIT_MS {
                break;
            }
        }
        waits
    }

    fn next(&mut self) -> i32 {
        let wait = self.next_ms;
        self.next_ms = (wait * 2).min(LONGEST_WAIT_MS);
        wait
    }
}

#[cfg(test)]
mod tests;
