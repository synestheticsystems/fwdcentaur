//! The loop run through its loads of the page, on a clock that goes from one wait to the next, against
//! a server, a socket and a person that do as a test sets out.

use super::*;
use crate::http::{Answer, Unreachable};
use futures::task::noop_waker;
use std::cell::{Cell, RefCell};
use std::future::poll_fn;
use std::task::{Context, Poll};

const SECOND: i64 = 1_000;
const MINUTE: i64 = 60 * SECOND;
const HOUR: i64 = 60 * MINUTE;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Did {
    AskedForTicket,
    Opened,
    ShowedCode,
    Forgot,
    Reloaded,
}
use Did::*;

/// A display and all it meets. What lies outside it is a function of the time since the test began.
struct Scene {
    now: Cell<i64>,
    /// When what the loop waits for now would come.
    alarms: RefCell<Vec<i64>>,
    did: RefCell<Vec<(i64, Did)>>,
    said: RefCell<Vec<String>>,
    kept: RefCell<Option<Pairing>>,
    failed: Cell<u32>,
    reloading: Cell<bool>,
    /// Whether the configuration loads.
    configures: fn(i64) -> bool,
    /// The server's answer to a request for a ticket.
    ticket: fn(i64) -> Result<Answer, Unreachable>,
    /// Whether the socket can be up.
    connects: fn(i64) -> bool,
    /// Whether the server gives the page.
    serves: fn(i64) -> bool,
    /// How long a person takes to approve a code.
    approval: i64,
}

fn status(status: u16, body: &str) -> Result<Answer, Unreachable> {
    Ok(Answer { status, body: body.to_owned() })
}

fn given() -> Result<Answer, Unreachable> {
    status(200, r#"{"ticket":"t"}"#)
}

fn unreachable() -> Result<Answer, Unreachable> {
    Err(Unreachable::Failed("Failed to fetch".to_owned()))
}

/// A paired display whose server and socket are well.
fn scene() -> Scene {
    Scene {
        now: Cell::new(0),
        alarms: RefCell::default(),
        did: RefCell::default(),
        said: RefCell::default(),
        kept: RefCell::new(Some(Pairing { token: "first".into(), project: "p".into() })),
        failed: Cell::new(0),
        reloading: Cell::new(false),
        configures: |_| true,
        ticket: |_| given(),
        connects: |_| true,
        serves: |_| true,
        approval: MINUTE,
    }
}

impl Scene {
    fn note(&self, did: Did) {
        self.did.borrow_mut().push((self.now.get(), did));
    }

    async fn until(&self, time: i64) {
        poll_fn(|_| {
            if self.now.get() >= time {
                return Poll::Ready(());
            }
            self.alarms.borrow_mut().push(time);
            Poll::Pending
        })
        .await
    }

    /// Returns once `holds` of the time, looked at each second.
    async fn once(&self, holds: impl Fn(i64) -> bool) {
        while !holds(self.now.get()) {
            self.until(self.now.get() + SECOND).await;
        }
    }

    /// Runs the display until `end`, one load of its page after another, and gives what it did.
    fn run_until(&self, end: i64) -> Vec<(i64, Did)> {
        loop {
            let mut load = pin!(keep_showing(self));
            loop {
                self.alarms.borrow_mut().clear();
                if load.as_mut().poll(&mut Context::from_waker(&noop_waker())).is_ready() {
                    assert!(self.reloading.replace(false), "the loop ended and left the display as it was");
                    break;
                }
                let next = self.alarms.borrow().iter().copied().min();
                match next {
                    Some(next) if next <= end => self.now.set(next),
                    _ => return self.did.borrow().clone(),
                }
            }
        }
    }

    /// When the display did `what`.
    fn times(&self, what: Did) -> Vec<i64> {
        self.did.borrow().iter().filter(|(_, did)| *did == what).map(|(at, _)| *at).collect()
    }
}

impl Page for Scene {
    type Configuration = ();

    async fn sleep(&self, ms: i32) {
        self.until(self.now.get() + i64::from(ms)).await;
    }

    async fn configure(&self) {
        self.once(self.configures).await;
    }

    fn kept_pairing(&self) -> Option<Pairing> {
        self.kept.borrow().clone()
    }

    async fn pair(&self, _: &()) -> Result<Pairing, String> {
        self.note(ShowedCode);
        self.sleep(self.approval as i32).await;
        let pairing = Pairing { token: "next".into(), project: "p".into() };
        *self.kept.borrow_mut() = Some(pairing.clone());
        Ok(pairing)
    }

    fn forget_pairing(&self) {
        self.note(Forgot);
        *self.kept.borrow_mut() = None;
    }

    async fn ticket(&self, _: &(), _: &Pairing) -> Result<SocketTicket, ApiFailure> {
        self.note(AskedForTicket);
        SocketTicket::read((self.ticket)(self.now.get())?)
    }

    async fn open_graph(&self, _: &(), _: &Pairing, _: SocketTicket) -> Result<(), String> {
        self.once(self.connects).await;
        self.note(Opened);
        Ok(())
    }

    async fn connection(&self, up: bool) {
        self.once(|now| (self.connects)(now) == up).await;
    }

    fn say(&self, trouble: String) {
        self.said.borrow_mut().push(trouble);
    }

    fn failed_openings(&self) -> u32 {
        self.failed.get()
    }

    fn count_failed_openings(&self, failed: u32) {
        self.failed.set(failed);
    }

    async fn is_served(&self) -> bool {
        (self.serves)(self.now.get())
    }

    fn reload(&self) {
        self.note(Reloaded);
        self.reloading.set(true);
    }
}

// The ticket is good and the socket never comes up, and the connector would wait for it for good.
#[test]
fn an_opening_past_its_limit_starts_again_after_waits_that_grow_to_their_bound() {
    let scene = Scene { connects: |_| false, ..scene() };
    scene.run_until(HOUR);
    let (limit, longest) = (i64::from(OPENING_LIMIT_MS), i64::from(LONGEST_WAIT_MS));
    let loads: Vec<i64> = [0].into_iter().chain(scene.times(Reloaded)).collect();
    let waits: Vec<i64> = loads.windows(2).map(|pair| pair[1] - pair[0] - limit).collect();
    assert_eq!(waits[..6], [10 * SECOND, 20 * SECOND, 40 * SECOND, 80 * SECOND, longest, longest]);
    assert_eq!(
        scene.said.borrow()[0],
        "The project did not open within 2 minutes. The wallboard tries again by itself."
    );
    assert!(scene.kept.borrow().is_some(), "a socket that does not open says nothing of the pairing");
}

#[test]
fn the_limit_holds_for_the_configuration_too() {
    let scene = Scene { configures: |now| now >= HOUR, ..scene() };
    scene.run_until(10 * MINUTE);
    assert_eq!(scene.times(Reloaded)[0], i64::from(OPENING_LIMIT_MS + FIRST_WAIT_MS));
}

#[test]
fn a_connection_that_comes_within_the_limit_opens_the_project_and_the_display_stays() {
    let scene = Scene { connects: |now| now >= MINUTE, ..scene() };
    assert_eq!(scene.run_until(HOUR), [(0, AskedForTicket), (MINUTE, Opened)]);
}

#[test]
fn a_code_waits_for_its_person_past_the_limit_which_runs_anew_once_they_approve() {
    let scene = Scene {
        configures: |now| now >= SECOND,
        connects: |now| now >= HOUR + 100 * SECOND,
        approval: HOUR,
        ..scene()
    };
    *scene.kept.borrow_mut() = None;
    let did = scene.run_until(2 * HOUR);
    assert_eq!(did, [(SECOND, ShowedCode), (HOUR + SECOND, AskedForTicket), (HOUR + 100 * SECOND, Opened)]);
}

#[test]
fn a_401_leads_back_to_pairing_whatever_its_body() {
    let refusals: [fn(i64) -> Result<Answer, Unreachable>; 3] = [
        |now| if now < MINUTE { status(401, "") } else { given() },
        |now| if now < MINUTE { status(401, "<html>401</html>") } else { given() },
        |now| {
            if now < MINUTE {
                return status(401, r#"{"code":"credential_refused","message":"Pair again."}"#);
            }
            given()
        },
    ];
    for ticket in refusals {
        let scene = Scene { ticket, ..scene() };
        let did = scene.run_until(HOUR);
        let paired = [(0, AskedForTicket), (0, Forgot), (0, Reloaded), (0, ShowedCode)];
        assert_eq!(did, [&paired[..], &[(MINUTE, AskedForTicket), (MINUTE, Opened)]].concat());
    }
}

#[test]
fn a_server_that_fails_or_is_out_of_reach_for_an_hour_unpairs_no_display() {
    let failures: [fn(i64) -> Result<Answer, Unreachable>; 4] = [
        |now| if now < HOUR { status(500, r#"{"code":"internal","message":"Later."}"#) } else { given() },
        |now| if now < HOUR { status(502, "<html>") } else { given() },
        |now| if now < HOUR { status(403, "") } else { given() },
        |now| if now < HOUR { unreachable() } else { given() },
    ];
    for ticket in failures {
        let scene = Scene { ticket, ..scene() };
        scene.run_until(2 * HOUR);
        assert!(scene.times(Forgot).is_empty() && scene.times(ShowedCode).is_empty());
        let opened = scene.times(Opened);
        assert_eq!(opened.len(), 1, "it opens once the server is back, and stays");
        assert!((HOUR..=HOUR + i64::from(LONGEST_WAIT_MS)).contains(&opened[0]), "{opened:?}");
        assert_eq!(scene.failed.get(), 0, "and the next failure finds the waits short again");
    }
}

// A load over a network that is down would leave the browser's own error page, which tries nothing.
#[test]
fn the_page_is_loaded_again_only_once_the_server_gives_it() {
    let scene =
        Scene { ticket: |now| if now < HOUR { unreachable() } else { given() }, serves: |now| now >= HOUR, ..scene() };
    scene.run_until(2 * HOUR);
    let loaded = scene.times(Reloaded);
    assert_eq!(loaded.len(), 1);
    assert!((HOUR..=HOUR + i64::from(LONGEST_WAIT_MS)).contains(&loaded[0]), "{loaded:?}");
    assert_eq!(*scene.said.borrow().last().unwrap(), "Waiting for the server. The wallboard tries again by itself.");
}

/// Whether a socket is up that is down for `outage` once an hour has passed.
fn up_but_for(outage: i64, now: i64) -> bool {
    !(HOUR..HOUR + outage).contains(&now)
}

#[test]
fn an_open_display_whose_connection_comes_back_loads_the_page_and_asks_for_no_ticket_before() {
    let scene = Scene { connects: |now| up_but_for(MINUTE, now), ..scene() };
    let back = HOUR + MINUTE;
    assert_eq!(
        scene.run_until(2 * HOUR),
        [(0, AskedForTicket), (0, Opened), (back, Reloaded), (back, AskedForTicket), (back, Opened)]
    );
}

#[test]
fn an_open_display_asks_for_a_ticket_again_once_its_connection_has_stayed_away() {
    let scene = Scene { connects: |now| up_but_for(4 * MINUTE, now), ..scene() };
    let asked = HOUR + i64::from(OUTAGE_LIMIT_MS);
    assert_eq!(
        scene.run_until(2 * HOUR),
        [
            (0, AskedForTicket),
            (0, Opened),
            (asked, AskedForTicket),
            (asked, Reloaded),
            (asked, AskedForTicket),
            (HOUR + 4 * MINUTE, Opened)
        ]
    );
}

// Its token has ended while it was open: the connector would go on with the ticket it has for good.
#[test]
fn an_open_display_whose_token_is_refused_after_an_outage_shows_a_code() {
    let scene = Scene {
        connects: |now| now < HOUR || now >= HOUR + 30 * MINUTE,
        ticket: |now| if now < HOUR || now >= HOUR + 30 * MINUTE { given() } else { status(401, "") },
        approval: HOUR,
        ..scene()
    };
    let asked = HOUR + i64::from(OUTAGE_LIMIT_MS);
    assert_eq!(
        scene.run_until(4 * HOUR),
        [
            (0, AskedForTicket),
            (0, Opened),
            (asked, AskedForTicket),
            (asked, Forgot),
            (asked, Reloaded),
            (asked, ShowedCode),
            (asked + HOUR, AskedForTicket),
            (asked + HOUR, Opened)
        ]
    );
}

#[test]
fn an_open_display_keeps_its_last_view_and_its_pairing_while_the_server_is_away() {
    let scene = Scene {
        connects: |now| up_but_for(HOUR, now),
        ticket: |now| if up_but_for(HOUR, now) { given() } else { unreachable() },
        ..scene()
    };
    scene.run_until(3 * HOUR);
    assert!(scene.times(Forgot).is_empty());
    assert_eq!(scene.times(Reloaded), [2 * HOUR], "the page that holds the last view stays until the server is back");
    let asked = scene.times(AskedForTicket);
    assert!(asked.len() > 10, "it goes on asking: {asked:?}");
}

#[test]
fn the_waits_stop_growing_however_many_openings_failed() {
    let mut waits = Waits::after(u32::MAX);
    assert_eq!((waits.next(), waits.next()), (LONGEST_WAIT_MS, LONGEST_WAIT_MS));
}
