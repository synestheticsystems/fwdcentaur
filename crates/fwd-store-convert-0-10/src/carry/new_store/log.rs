//! What Ankurah logs while it runs. It goes on after some things that a conversion must not pass over, such as
//! a definition it cannot read, and says so in its log alone.

use std::fmt::{self, Write};
use std::future::Future;
use std::sync::{Arc, Mutex};

use tracing::dispatcher::{self, Dispatch};
use tracing::field::{Field, Visit};
use tracing::level_filters::LevelFilter;
use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Level, Metadata, Subscriber};

use super::NewStoreError;

/// What `work` gives, unless something was logged as a warning or as an error on any of its threads. When it
/// returns nothing that `work` started is running any longer.
pub(super) fn without_a_warning<T>(work: impl Future<Output = Result<T, NewStoreError>>) -> Result<T, NewStoreError> {
    let warnings = Warnings::default();
    let log = Dispatch::new(warnings.clone());
    let log_of_thread = log.clone();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        // For as long as the thread is there, which no longer has another log to go back to.
        .on_thread_start(move || std::mem::forget(dispatcher::set_default(&log_of_thread)))
        .build()
        .map_err(NewStoreError::Runtime)?;
    let done = dispatcher::with_default(&log, || {
        let done = runtime.block_on(work);
        drop(runtime);
        done
    })?;
    let warnings = std::mem::take(&mut *warnings.0.lock().expect("no thread panics while it adds one"));
    match warnings.is_empty() {
        true => Ok(done),
        false => Err(NewStoreError::Warned(warnings)),
    }
}

#[derive(Clone, Default)]
struct Warnings(Arc<Mutex<Vec<String>>>);

impl Subscriber for Warnings {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        metadata.is_event() && *metadata.level() <= Level::WARN
    }

    fn max_level_hint(&self) -> Option<LevelFilter> {
        Some(LevelFilter::WARN)
    }

    fn event(&self, event: &Event<'_>) {
        let mut line = Line(event.metadata().target().to_owned());
        event.record(&mut line);
        self.0.lock().expect("no thread panics while it adds one").push(line.0);
    }

    // No span is enabled.
    fn new_span(&self, _: &Attributes<'_>) -> Id {
        Id::from_u64(1)
    }
    fn record(&self, _: &Id, _: &Record<'_>) {}
    fn record_follows_from(&self, _: &Id, _: &Id) {}
    fn enter(&self, _: &Id) {}
    fn exit(&self, _: &Id) {}
}

struct Line(String);

impl Visit for Line {
    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        let written = match field.name() {
            "message" => write!(self.0, ": {value:?}"),
            name => write!(self.0, ", {name} = {value:?}"),
        };
        written.expect("a string takes whatever is written to it");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_warning_on_any_thread_of_the_work_fails_it_and_what_is_less_does_not() {
        let logging = |level: Level, off_the_thread: bool| {
            without_a_warning(async move {
                let log = move || match level {
                    Level::ERROR => tracing::error!(record = 7, "it is lost"),
                    Level::WARN => tracing::warn!(record = 7, "it is passed over"),
                    _ => tracing::info!(record = 7, "it is read"),
                };
                match off_the_thread {
                    true => tokio::task::spawn_blocking(log).await.unwrap(),
                    false => log(),
                }
                Ok("done")
            })
        };
        for off_the_thread in [true, false] {
            assert!(matches!(logging(Level::INFO, off_the_thread), Ok("done")));
            for (level, said) in [(Level::WARN, "it is passed over"), (Level::ERROR, "it is lost")] {
                let Err(NewStoreError::Warned(warnings)) = logging(level, off_the_thread) else {
                    panic!("{level}, {off_the_thread}")
                };
                assert_eq!(warnings, [format!("{}: {said}, record = 7", module_path!())]);
            }
        }
    }

    #[test]
    fn the_works_own_error_is_the_one_that_is_told() {
        let failed = without_a_warning(async {
            tracing::warn!("it is passed over");
            Err::<(), _>(NewStoreError::Damaged(vec!["a page".into()]))
        });
        assert!(matches!(failed, Err(NewStoreError::Damaged(_))));
    }
}
