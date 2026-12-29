//! Log line with nobody reading stderr is dropped, app goes on; `eprintln!` panics there.

#![allow(clippy::unwrap_used)]

use std::io::Read as _;
use std::process::{Command, Stdio};

use deltachat_jsonrpc::log_to_stderr;

const CHILD: &str = "PIIRIT_TEST_STDERR_CHILD";

#[test]
fn a_log_line_survives_a_closed_stderr() {
    if std::env::var_os(CHILD).is_some() {
        // Ends once parent has let go of the other end of stderr.
        std::io::stdin().read_to_end(&mut Vec::new()).unwrap();
        log_to_stderr(format_args!("piirit: nobody reads this"));
        return;
    }
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "a_log_line_survives_a_closed_stderr"])
        .arg("--nocapture")
        .env(CHILD, "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    drop(child.stderr.take());
    drop(child.stdin.take());
    assert!(
        child.wait().unwrap().success(),
        "the line panicked: stderr was closed"
    );
}
