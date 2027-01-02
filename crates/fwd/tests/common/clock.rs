//! How a suite that asserts something of one hour of the clock keeps clear of that hour's end (active_hours,
//! mcp.rs, memories, src/mcp/assistant/tests).

/// Waits for the next hour of the clock where this one ends within a minute, so that what a test does in less
/// than a minute from here on it does in one hour, and on one day. One that takes longer may still run into the
/// next.
pub fn early_in_an_hour() {
    let left = 3_600_000 - fwd_core::now_ms().rem_euclid(3_600_000);
    if left < 60_000 {
        std::thread::sleep(std::time::Duration::from_millis(left as u64));
    }
}
