//! A followed view as its reader has it: the running command and the lines it prints, each awaited
//! within a deadline of the test's own.

use super::*;
use std::io::{BufRead, BufReader, Read};
use std::process::{Child, ExitStatus};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};

/// How long a test waits for a document it knows is coming.
pub const SOON: Duration = Duration::from_secs(30);

/// A running `fwd session view --follow`, or a shell that runs one, its standard output read line
/// by line by a thread of its own. It is killed when the test ends.
pub struct Stream {
    pub child: Child,
    lines: Receiver<String>,
}

impl Stream {
    /// The view of the session `name` names, followed.
    pub fn start(s: &Scratch, name: &str) -> Result<Stream> {
        Stream::of(s.command(s.dir.path(), None, &["session", "view", name, "--follow"]))
    }

    pub fn of(mut command: Command) -> Result<Stream> {
        let mut child = command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
        let out = child.stdout.take().ok_or_else(|| anyhow!("no stdout"))?;
        let (sent, lines) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(out).lines() {
                let Ok(line) = line else { break };
                if sent.send(line).is_err() {
                    break;
                }
            }
        });
        Ok(Stream { child, lines })
    }

    /// The next line the stream prints, within `limit`.
    pub fn line(&self, limit: Duration) -> Result<String> {
        self.lines.recv_timeout(limit).map_err(|why| anyhow!("no line within {}s: {why}", limit.as_secs()))
    }

    /// The next document the stream prints, within `limit`, past any empty line.
    pub fn document(&self, limit: Duration) -> Result<Value> {
        let until = std::time::Instant::now() + limit;
        loop {
            let left = until.saturating_duration_since(std::time::Instant::now());
            let line = self.line(left)?;
            if !line.is_empty() {
                return Ok(serde_json::from_str(&line)?);
            }
        }
    }

    /// The next document the stream prints that `shows` the whole of a change, within `limit`, past
    /// those that show only part of it, as an act that writes more than one record can print as
    /// two; failing, it gives the last document it read past.
    pub fn document_showing(&self, limit: Duration, shows: impl Fn(&Value) -> bool) -> Result<Value> {
        let until = std::time::Instant::now() + limit;
        let mut last = None;
        loop {
            let left = until.saturating_duration_since(std::time::Instant::now());
            let document = self.document(left).map_err(|why| match &last {
                Some(last) => anyhow!("no document within {}s showed it ({why}); the last: {last}", limit.as_secs()),
                None => why,
            })?;
            if shows(&document) {
                return Ok(document);
            }
            last = Some(document);
        }
    }

    /// The lines left, once standard output closes within `limit`.
    pub fn rest(&self, limit: Duration) -> Result<Vec<String>> {
        let until = std::time::Instant::now() + limit;
        let mut rest = Vec::new();
        loop {
            match self.lines.recv_timeout(until.saturating_duration_since(std::time::Instant::now())) {
                Ok(line) => rest.push(line),
                Err(RecvTimeoutError::Disconnected) => return Ok(rest),
                Err(RecvTimeoutError::Timeout) => {
                    return Err(anyhow!("the stream had not ended {}s on: {rest:?}", limit.as_secs()))
                }
            }
        }
    }

    /// The stream's exit, once its standard output closes within `limit`, the lines it printed
    /// before, and what it said on standard error; one that has not ended by then is killed, and the
    /// failure gives what it had said there.
    pub fn exit(mut self, limit: Duration) -> Result<(ExitStatus, Vec<String>, String)> {
        let rest = self.rest(limit);
        if rest.is_err() {
            self.child.kill()?;
        }
        let status = self.child.wait()?;
        // Read as bytes: a stream killed with its pipe full can end in the middle of a character.
        let mut said = Vec::new();
        if let Some(mut err) = self.child.stderr.take() {
            err.read_to_end(&mut said)?;
        }
        let said = String::from_utf8_lossy(&said).into_owned();
        let rest = rest.map_err(|why| anyhow!("{why}; on standard error: {said:?}"))?;
        Ok((status, rest, said))
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
