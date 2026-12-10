//! `nsh-motion`: render TSX compositions to video, stills and PNG sequences.

use std::process::ExitCode;

fn main() -> ExitCode {
    nsh_motion::cli::run(nsh_motion::Extensions::default())
}
