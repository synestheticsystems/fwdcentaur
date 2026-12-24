use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use fwd_store_convert_0_10::account::Account;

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
    /// Reads a data folder and prints what its store holds, or why it is refused.
    Survey {
        /// The data folder (stop its daemon first).
        #[arg(long)]
        from: PathBuf,
    },
}

fn main() -> ExitCode {
    let Args { command: Command::Survey { from } } = Args::parse();
    match Account::of(&from) {
        Ok(account) => {
            print!("{account}");
            ExitCode::SUCCESS
        }
        Err(refusal) => {
            eprintln!("error: {} is refused: {refusal}", from.display());
            ExitCode::FAILURE
        }
    }
}
