//! What `fwd` itself says on standard error. A command is a node too, whose log goes there: one that ends
//! while its node is still applying an update may leave a line of that log after what it says, and how often it
//! does turns on how busy the machine is. So no test of this suite compares a command's standard error but
//! without those lines ([`Ended`](super::Ended)).

use chrono::DateTime;

/// `err`, the standard error of a command, without the lines of its node's log.
pub(super) fn without_it(err: &str) -> String {
    err.split_inclusive('\n').filter(|line| !is_of_it(line)).collect()
}

/// Whether `line` opens as each line of the log does: with its time, and then its level.
fn is_of_it(line: &str) -> bool {
    let mut words = line.split_whitespace();
    let (time, level) = (words.next().unwrap_or_default(), words.next().unwrap_or_default());
    line.starts_with(time)
        && DateTime::parse_from_rfc3339(time).is_ok()
        && ["ERROR", "WARN", "INFO", "DEBUG", "TRACE"].contains(&level)
}

#[test]
fn the_lines_of_the_nodes_log_are_left_out_and_nothing_else() {
    let log = "2027-01-02T00:39:09.823978Z  WARN ankurah_core::node::applier: failed to apply update for AZtask: retrieval error: Storage error: Task join error: task 31 was cancelled\n";
    let said = "fwd: @impl-1 is bound to this thread\n";
    for (err, left) in [
        (format!("{said}{log}"), said),
        (format!("{log}{said}{log}"), said),
        (log.to_string(), ""),
        (log.trim_end().to_string(), ""),
    ] {
        assert_eq!(without_it(&err), left, "{err}");
    }
    for its_own in [
        "fwd: the hold ends at 2027-01-02T00:39:09.823978Z  WARN whoever waits for it\n",
        "2027-01-02T00:39:09.823978Z is when the hold ends\n",
        "2027-01-02 WARN is no time of the log's\n",
        "  2027-01-02T00:39:09.823978Z  WARN is indented\n",
        "WARN\n",
        "\n",
        "Error: no end of a line",
    ] {
        assert_eq!(without_it(its_own), its_own);
    }
}
