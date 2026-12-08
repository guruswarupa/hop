use std::sync::{Arc, Mutex};
use std::time::Duration;

use hop_net::iroh::address_lookup::MemoryLookup;
use hop_net::{Net, NetConfig};
use hop_proto::{Content, Identity};
use hop_store::Store;

async fn node(lookup: &MemoryLookup) -> (Identity, Arc<Mutex<Store>>, Net) {
    let id = Identity::generate();
    let store = Arc::new(Mutex::new(Store::open_in_memory(id.clone()).unwrap()));
    let dir = tempfile::tempdir().unwrap().keep();
    let blobs = Arc::new(Mutex::new(
        hop_store::BlobStore::open(&dir, 1 << 20).unwrap(),
    ));
    let net = Net::start(
        store.clone(),
        blobs,
        &id,
        NetConfig::local_test(lookup.clone()),
    )
    .await
    .unwrap();
    (id, store, net)
}

async fn eventually(mut f: impl FnMut() -> bool) -> bool {
    for _ in 0..100 {
        if f() {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    false
}

#[tokio::test(flavor = "multi_thread")]
async fn two_nodes_sync_and_push() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter("hop_net=debug")
        .try_init();
    let lookup = MemoryLookup::new();
    let (_a, sa, na) = node(&lookup).await;
    let (b, sb, nb) = node(&lookup).await;
    // B has history before A follows.
    let m = sb
        .lock()
        .unwrap()
        .publish(Content::post("old", None, None, None))
        .unwrap();
    nb.announce(&m, false);
    let f = sa
        .lock()
        .unwrap()
        .publish(Content::Follow { feed: b.public() })
        .unwrap();
    na.announce(&f, true);
    assert!(
        eventually(|| sa
            .lock()
            .unwrap()
            .head(&b.public())
            .unwrap()
            .is_some_and(|h| h.0 == 1))
        .await,
        "initial sync"
    );
    // Live push.
    let m2 = sb
        .lock()
        .unwrap()
        .publish(Content::post("new", None, None, None))
        .unwrap();
    nb.announce(&m2, false);
    assert!(
        eventually(|| sa
            .lock()
            .unwrap()
            .head(&b.public())
            .unwrap()
            .is_some_and(|h| h.0 == 2))
        .await,
        "live push"
    );
    assert!(na.stats().msgs_new >= 2);
    na.shutdown().await;
    nb.shutdown().await;
}
