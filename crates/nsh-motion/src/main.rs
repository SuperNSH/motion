//! `nsh-motion`: render TSX compositions to video, stills and PNG sequences.

mod cli;

fn main() -> std::process::ExitCode {
    cli::run()
}
