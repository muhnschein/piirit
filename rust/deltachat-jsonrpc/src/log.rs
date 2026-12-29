//! What the app has to say on stderr, for the phone's journal.

use std::fmt::Arguments;
use std::io::Write as _;

/// One line to stderr. Not `eprintln!`: that panics once nobody reads stderr.
pub fn log_to_stderr(line: Arguments<'_>) {
    writeln!(std::io::stderr().lock(), "{line}").ok();
}
