#![forbid(unsafe_code)]

use clap::{Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(name = "relaytrace-cli", version, about = "CLI for relaytrace")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Verify CLI wiring and print readiness status.
    Doctor,
}

fn main() {
    let cli = Cli::parse();
    match cli.command {
        Commands::Doctor => println!("relaytrace-cli ready"),
    }
}
