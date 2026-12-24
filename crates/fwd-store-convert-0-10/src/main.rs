use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use fwd_store_convert_0_10::run;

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
}

fn main() -> ExitCode {
    let Args { command: Command::Survey { from, report } } = Args::parse();
    match run::survey(&from, &report) {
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
