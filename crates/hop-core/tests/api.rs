//! Offline API tests: paging cursors, repost metadata, has_identity.

mod common;

use hop_core::{HopNode, NodeConfig, has_identity};

fn open(dir: &str) -> std::sync::Arc<HopNode> {
    HopNode::open(dir.to_string(), NodeConfig::default()).unwrap()
}

#[test]
fn has_identity_tracks_the_key_file() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path().join("hop").to_string_lossy().to_string();
    assert!(!has_identity(dir.clone()), "nothing there yet");
    let node = open(&dir);
    assert!(has_identity(dir.clone()));
    let feed = node.me().unwrap().feed;
    drop(node);
    // Re-opening keeps the same identity.
    assert_eq!(open(&dir).me().unwrap().feed, feed);
}

#[test]
fn timeline_paging_with_sort_ts_visits_every_post_once() {
    let d = tempfile::tempdir().unwrap();
    let node = open(&d.path().to_string_lossy());
    let mut ids = Vec::new();
    for i in 0..25 {
        ids.push(node.post(format!("post {i}"), None, None).unwrap().id);
        // Cursors are millisecond timestamps; keep posts in distinct ms.
        std::thread::sleep(std::time::Duration::from_millis(3));
    }
    // Repost my own first post: it appears again near the top, with repost metadata.
    node.repost(ids[0].clone()).unwrap();

    let mut seen = Vec::new();
    let mut cursor = None;
    loop {
        let page = node.home_timeline(7, cursor).unwrap();
        if page.is_empty() {
            break;
        }
        for p in &page {
            if let Some(ts) = p.repost_ts {
                assert!(p.reposted_by.is_some());
                assert_eq!(p.sort_ts, ts);
            } else {
                assert!(p.reposted_by.is_none());
            }
        }
        cursor = Some(page.iter().map(|p| p.sort_ts).min().unwrap());
        seen.extend(page.into_iter().map(|p| p.id));
    }
    let mut unique = seen.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(unique.len(), 25, "every post shows up: {seen:?}");
}

#[test]
fn likes_by_pages_by_like_time() {
    let d = tempfile::tempdir().unwrap();
    let node = open(&d.path().to_string_lossy());
    let me = node.me().unwrap().feed;
    let a = node.post("older post".into(), None, None).unwrap();
    let b = node.post("newer post".into(), None, None).unwrap();
    node.like(b.id.clone()).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(3));
    node.like(a.id.clone()).unwrap();
    let likes = node.likes_by(me.clone(), 1, None).unwrap();
    assert_eq!(likes[0].id, a.id, "most recent like first");
    let next = node.likes_by(me, 1, Some(likes[0].sort_ts)).unwrap();
    assert_eq!(next.len(), 1);
    assert_eq!(next[0].id, b.id);
}

/// Regression: create_invite right after start() waits for a relay address;
/// that wait used to panic ("no reactor running") when called off-runtime.
#[test]
fn create_invite_while_relay_is_unreachable_does_not_panic() {
    use hop_core::{NetConfig, NodeOptions, RelayChoice};
    let d = tempfile::tempdir().unwrap();
    let mut net = NetConfig::local_test(Default::default());
    net.relay = RelayChoice::Custom(vec!["http://127.0.0.1:9/".into()]);
    let node = HopNode::open_with(
        &d.path().to_string_lossy(),
        NodeConfig::default(),
        NodeOptions {
            net: Some(net),
            ..Default::default()
        },
    )
    .unwrap();
    node.start().unwrap();
    let t = std::time::Instant::now();
    let code = node.create_invite().unwrap();
    assert!(code.starts_with("hop1."));
    assert!(t.elapsed() < std::time::Duration::from_secs(10));
    node.stop();
}
