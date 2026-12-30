//! What the app has to say on stderr, for the phone's journal.

use std::fmt::Arguments;
use std::io::Write as _;

/// One line to stderr, formatted as `format!` does. Not `eprintln!`: that panics once nobody
/// reads stderr.
#[macro_export]
macro_rules! log_line {
    ($($words:tt)*) => {
        $crate::write_line(format_args!($($words)*))
    };
}

/// [`log_line!`]'s function.
#[doc(hidden)]
pub fn write_line(line: Arguments<'_>) {
    writeln!(std::io::stderr().lock(), "{line}").ok();
}
