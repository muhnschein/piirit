//! Timed vs untimed calls. Own binary: [`set_call_timeout`] is process-wide.

use std::future::Future;
use std::task::Poll;
use std::time::Duration;

use deltachat_jsonrpc::{set_call_timeout, RpcClient, RpcError};

/// Untimed call outlives cap that ends a timed one sent after it.
#[tokio::test]
async fn an_untimed_call_outlasts_the_cap_on_timed_ones() {
    set_call_timeout(Duration::from_millis(200));
    let client = RpcClient::spawn(
        env!("CARGO_BIN_EXE_fake-rpc-test-server"),
        Vec::<&str>::new(),
    )
    .await
    .expect("spawn fake server");

    // First poll writes request; fake answers `hold` only after `release`.
    let mut untimed = std::pin::pin!(client.call_untimed::<_, String>("hold", ()));
    assert!(
        std::future::poll_fn(|cx| Poll::Ready(untimed.as_mut().poll(cx).is_pending())).await,
        "the held call was answered before anything released it"
    );

    // Sent later, so its cap ends later than any the untimed call could have.
    let timed = client.call::<_, String>("hold", ()).await;
    assert!(
        matches!(timed, Err(RpcError::Timeout { .. })),
        "a timed call outlived its cap: {timed:?}"
    );
    // Back to default: rest of test must not race short cap. Held call keeps none.
    set_call_timeout(Duration::from_secs(60));
    assert!(
        std::future::poll_fn(|cx| Poll::Ready(untimed.as_mut().poll(cx).is_pending())).await,
        "the untimed call ended with the cap"
    );

    // One `release` per held request; abandoned one's answer goes nowhere.
    for _ in 0..2 {
        let released: String = client.call_unit("release").await.expect("release call");
        assert_eq!(released, "released");
    }
    assert_eq!(untimed.await.expect("untimed call"), "held-done");

    let gone: Result<serde_json::Value, RpcError> = client.call_unit("quit").await;
    assert!(matches!(gone, Err(RpcError::TransportClosed)), "{gone:?}");
    if let Err(err) = client.shutdown().await {
        panic!("shutdown: {err}");
    }
}
