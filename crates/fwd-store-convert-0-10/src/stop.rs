//! How a run is asked to end before it is done. It looks for that between the parts of its work and while it
//! waits for a program, and then ends as after an error, so that all it has made goes the way it goes then.

use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Debug, thiserror::Error)]
#[error("the run was asked to end before it was done")]
pub struct Stopped;

/// Tells whether the run is asked to end.
#[derive(Clone, Copy)]
pub struct Stop<'a>(&'a dyn Fn() -> bool);

impl<'a> Stop<'a> {
    pub fn when(asked: &'a dyn Fn() -> bool) -> Self {
        Self(asked)
    }

    /// Fails where the run is asked to end.
    pub fn look(self) -> Result<(), Stopped> {
        match (self.0)() {
            true => Err(Stopped),
            false => Ok(()),
        }
    }
}

impl Stop<'static> {
    /// Never asks. It is for a run that a signal can end on the spot, since it makes nothing but its report.
    pub const NEVER: Self = Self(&|| false);
}

static SIGNALLED: AtomicBool = AtomicBool::new(false);

/// Has SIGINT, SIGTERM and SIGHUP ask for the end of the run, from now on, where each would have ended the
/// process on the spot.
pub fn on_a_signal() -> Stop<'static> {
    extern "C" fn ask(_: libc::c_int) {
        SIGNALLED.store(true, Ordering::Relaxed);
    }
    // SAFETY: zeroes are a `sigset_t`, and the handler does nothing but store into an atomic, which a signal may
    // interrupt anything for.
    unsafe {
        let mut asking = std::mem::zeroed();
        libc::sigemptyset(&mut asking);
        for signal in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP] {
            libc::signal(signal, ask as extern "C" fn(libc::c_int) as libc::sighandler_t);
            libc::sigaddset(&mut asking, signal);
        }
        // Whoever started this process can have had them blocked, and then it would never be asked. One that came
        // before is let through here, now that it has its handler.
        libc::pthread_sigmask(libc::SIG_UNBLOCK, &asking, std::ptr::null_mut());
    }
    Stop(&|| SIGNALLED.load(Ordering::Relaxed))
}
