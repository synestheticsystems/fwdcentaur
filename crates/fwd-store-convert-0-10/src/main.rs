use std::io::{self, Write};
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use clap::{Args, Parser, Subcommand};
use fwd_store_convert_0_10::run::{self, Given};
use fwd_store_convert_0_10::{programs, stop};

/// Makes out of a fwd data folder whose store Ankurah c8df01cc wrote one whose store Ankurah 0.10 reads. The
/// former folder is only read. The new one gets its name once the judge has passed it.
#[derive(Parser)]
#[command(version, args_conflicts_with_subcommands = true, subcommand_negates_reqs = true)]
struct Command {
    #[command(subcommand)]
    alone: Option<Alone>,
    #[command(flatten)]
    conversion: Option<ConvertArgs>,
}

#[derive(Args)]
struct ConvertArgs {
    /// The data folder (stop its daemon first).
    #[arg(long, value_name = "FOLDER")]
    from: PathBuf,
    /// The data folder to make. Nothing is there yet.
    #[arg(long, value_name = "FOLDER")]
    to: PathBuf,
    /// The build of fwd that wrote the data folder. It is run on a copy, where it must have nothing left to carry
    /// over.
    #[arg(long, value_name = "PROGRAM")]
    old_fwd: PathBuf,
    /// How long a call of that build can take.
    #[arg(long, value_name = "SECONDS", default_value_t = 300)]
    old_fwd_timeout: u64,
    /// The program that decides whether the new folder may be used, fwd-store-judge-0-10.
    #[arg(long, value_name = "PROGRAM")]
    judge: PathBuf,
    /// The folder to make for the report. It names the records by their ids, and has a copy of the new store.
    #[arg(long, value_name = "FOLDER")]
    report: PathBuf,
}

#[derive(Subcommand)]
enum Alone {
    /// Reads a data folder, works out what it becomes, and writes a report of that or of why the folder is
    /// refused. Makes no other folder and starts no other program.
    Survey {
        /// The data folder (stop its daemon first).
        #[arg(long, value_name = "FOLDER")]
        from: PathBuf,
        /// The folder to make for the report. It names the folder's records by their ids.
        #[arg(long, value_name = "FOLDER")]
        report: PathBuf,
    },
}

fn main() -> ExitCode {
    let (from, done) = match Command::parse() {
        Command { alone: Some(Alone::Survey { from, report }), .. } => {
            let done = run::survey(&from, &report);
            (from, done)
        }
        Command { conversion: Some(ConvertArgs { from, to, old_fwd, old_fwd_timeout, judge, report }), .. } => {
            let old_fwd_limit = Duration::from_secs(old_fwd_timeout);
            let given = Given { from, to, old_fwd, old_fwd_limit, judge, report };
            programs::keep_each_until_waited_for();
            let done = run::convert(&given, stop::on_a_signal());
            let done = done.map(|text| format!("{text}\n{} is made and judged\n", given.to.display()));
            (given.from, done)
        }
        Command { alone: None, conversion: None } => unreachable!("the arguments of a conversion are required"),
    };
    // What is said here is in the report too, and the work is done or undone: a terminal that is gone by now
    // changes nothing of that.
    match done {
        Ok(text) => {
            let _ = write!(io::stdout(), "{text}");
            ExitCode::SUCCESS
        }
        Err(refusal) => {
            let _ = writeln!(io::stderr(), "error: {} is not converted: {refusal}", from.display());
            ExitCode::FAILURE
        }
    }
}
