use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use fwd_store_convert_0_10::{run, stop};

/// Carries a fwd data folder whose store Ankurah c8df01cc wrote to the stored format of Ankurah 0.10.
/// The folder is only read.
#[derive(Parser)]
#[command(version)]
struct Args {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Reads a data folder, works out what its store becomes, and writes a report of that or of why the
    /// folder is refused. Makes no store.
    Survey {
        /// The data folder (stop its daemon first).
        #[arg(long)]
        from: PathBuf,
        /// The folder to make for the report. It names the folder's records by their ids.
        #[arg(long)]
        report: PathBuf,
    },
    /// Writes what a store becomes into a new store, with the report of a survey, or says why it is refused.
    /// Takes the file of a store and makes one, and nothing else of a data folder.
    ConvertStore {
        /// The store, `store.sqlite` in its data folder (stop the daemon first).
        #[arg(long)]
        from: PathBuf,
        /// The store to make, `store-0.10.sqlite` in a data folder. Nothing is there yet.
        #[arg(long)]
        to: PathBuf,
        /// The folder to make for the report.
        #[arg(long)]
        report: PathBuf,
    },
}

fn main() -> ExitCode {
    let (from, done) = match Args::parse().command {
        Command::Survey { from, report } => {
            let done = run::survey(&from, &report);
            (from, done)
        }
        Command::ConvertStore { from, to, report } => {
            let done = run::convert_store(&from, &to, &report, stop::on_a_signal());
            (from, done)
        }
    };
    match done {
        Ok(text) => {
            print!("{text}");
            ExitCode::SUCCESS
        }
        Err(refusal) => {
            eprintln!("error: {} is refused: {refusal}", from.display());
            ExitCode::FAILURE
        }
    }
}
