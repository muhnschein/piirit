//! JSON-RPC double answering `get_system_info` only, for smoke test.
//! Separate from transport crate's: `CARGO_BIN_EXE_*` covers own package only.

use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

fn main() -> std::io::Result<()> {
    // Not `#[tokio::main]`: needs `macros` feature, a proc-macro crate app build doesn't need.
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?
        .block_on(serve());
    Ok(())
}

async fn serve() {
    let stdin = tokio::io::stdin();
    let mut lines = BufReader::new(stdin).lines();
    let mut stdout = tokio::io::stdout();

    while let Ok(Some(line)) = lines.next_line().await {
        if line.trim().is_empty() {
            continue;
        }
        let request: Value = match serde_json::from_str(&line) {
            Ok(v) => v,
            Err(_) => continue,
        };
        let Some(id) = request.get("id").cloned() else {
            continue;
        };
        // Real core's event long poll blocks until event; else server looks dead.
        if request.get("method").and_then(Value::as_str) == Some("get_next_event_batch") {
            continue;
        }
        let response = json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {"name": "fake-health-server", "version": "0.0.0-test"},
        });
        stdout.write_all(response.to_string().as_bytes()).await.ok();
        stdout.write_all(b"\n").await.ok();
        stdout.flush().await.ok();
    }
}
