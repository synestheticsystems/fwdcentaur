//! How a suite keeps what it asserts of one hour of the clock within that hour (active_hours, mcp.rs, memories).

/// Waits for the next hour of the clock where this one ends within a minute, so that what a test does in a
/// row it does in one hour, and on one day.
pub fn early_in_an_hour() {
    let left = 3_600_000 - fwd_core::now_ms().rem_euclid(3_600_000);
    if left < 60_000 {
        std::thread::sleep(std::time::Duration::from_millis(left as u64));
    }
}
