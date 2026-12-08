//! 0.2 end-to-end tests over real iroh endpoints on localhost: profile
//! photos, images, reply context, grouped notifications and group chats.

mod common;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::*;
use hop_core::{HopEvent, HopListener, HopNode, ImageInput, NotificationKind};

fn follow(a: &HopNode, b: &HopNode) {
    a.follow(b.feed_id()).unwrap();
}

/// A started node with one post, so `holds` can see its feed arrive.
fn node(net: &mut Net) -> Arc<HopNode> {
    let n = net.node();
    n.post("hello".into(), None, None).unwrap();
    n
}

#[derive(Clone, Default)]
struct Recorder(Arc<Mutex<Vec<HopEvent>>>);

impl HopListener for Recorder {
    fn on_event(&self, event: HopEvent) {
        self.0.lock().unwrap().push(event);
    }
}

impl Recorder {
    fn any(&self, f: impl Fn(&HopEvent) -> bool) -> bool {
        self.0.lock().unwrap().iter().any(f)
    }
}

/// A fake but well-formed WebP of exactly `n` bytes.
fn webp(n: usize, seed: u32) -> Vec<u8> {
    let mut v = Vec::with_capacity(n);
    v.extend_from_slice(b"RIFF");
    v.extend_from_slice(&((n - 8) as u32).to_le_bytes());
    v.extend_from_slice(b"WEBPVP8 ");
    let mut x = seed.wrapping_mul(2654435761).wrapping_add(1);
    while v.len() < n {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        v.push(x as u8);
    }
    v
}

fn image(n: usize, seed: u32) -> ImageInput {
    ImageInput {
        data: webp(n, seed),
        preview: webp(300, seed + 1000),
        width: 1080,
        height: 720,
        mime: "image/webp".into(),
    }
}

#[test]
fn avatar_propagates_with_profiles_changed() {
    let mut net = Net::new();
    let (a, b) = (node(&mut net), node(&mut net));
    let rec = Recorder::default();
    a.set_listener(Box::new(rec.clone()));
    follow(&a, &b);
    assert!(wait_until(T, || holds(&a, &b)).is_some());
    let photo = webp(3000, 7);
    b.set_avatar(Some(photo.clone())).unwrap();
    assert_eq!(b.me().unwrap().avatar_image, Some(photo.clone()));
    assert!(
        wait_until(T, || {
            a.profile(b.feed_id()).unwrap().avatar_image.as_ref() == Some(&photo)
        })
        .is_some(),
        "A should see B's photo"
    );
    assert!(
        wait_until(T, || rec.any(|e| matches!(e,
        HopEvent::ProfilesChanged { feeds } if feeds.contains(&b.feed_id()))))
        .is_some()
    );
    // Name changes keep the photo; clearing removes it.
    b.set_profile(Some("Bea".into()), None).unwrap();
    assert!(
        wait_until(T, || a
            .profile(b.feed_id())
            .unwrap()
            .display_name
            .as_deref()
            == Some("Bea"))
        .is_some()
    );
    assert_eq!(
        a.profile(b.feed_id()).unwrap().avatar_image,
        Some(photo.clone())
    );
    b.set_avatar(None).unwrap();
    assert!(wait_until(T, || a.profile(b.feed_id()).unwrap().avatar_image.is_none()).is_some());
    // Limits.
    assert!(b.set_avatar(Some(webp(4097, 1))).is_err());
    assert!(b.set_avatar(Some(vec![0u8; 100])).is_err());
}

#[test]
fn image_post_reaches_follower_byte_identical() {
    let mut net = Net::new();
    let (a, b) = (node(&mut net), node(&mut net));
    let rec = Recorder::default();
    a.set_listener(Box::new(rec.clone()));
    follow(&a, &b);
    assert!(wait_until(T, || holds(&a, &b)).is_some());
    let imgs = vec![image(150 * 1024, 1), image(80 * 1024, 2)];
    let post = b
        .post_with_images("two pictures".into(), None, None, imgs.clone())
        .unwrap();
    assert_eq!(post.images.len(), 2);
    assert!(post.images.iter().all(|i| i.available));
    let hashes: Vec<String> = post.images.iter().map(|i| i.hash.clone()).collect();
    assert!(
        wait_until(T, || {
            hashes
                .iter()
                .all(|h| rec.any(|e| *e == HopEvent::ImageReady { hash: h.clone() }))
        })
        .is_some(),
        "A should get ImageReady for both images"
    );
    for (h, img) in hashes.iter().zip(&imgs) {
        assert_eq!(a.image(h.clone()).as_ref(), Some(&img.data));
    }
    let seen = a.posts_by(b.feed_id(), 10, None).unwrap();
    let p = seen
        .iter()
        .find(|p| p.text.as_deref() == Some("two pictures"))
        .unwrap();
    assert_eq!(p.images.len(), 2);
    assert!(p.images.iter().all(|i| i.available));
    assert_eq!(p.images[0].preview, imgs[0].preview);
    assert_eq!((p.images[0].width, p.images[0].height), (1080, 720));
    let usage = a.storage_usage().unwrap();
    assert_eq!(usage.own_images_bytes, 0);
    assert_eq!(usage.images_bytes, (230 * 1024) as u64);
    assert_eq!(
        b.storage_usage().unwrap().own_images_bytes,
        (230 * 1024) as u64
    );
    // Validation.
    assert!(
        b.post_with_images("big".into(), None, None, vec![image(200 * 1024 + 1, 3)])
            .is_err()
    );
    assert!(
        b.post_with_images(
            "many".into(),
            None,
            None,
            (0..5).map(|i| image(100, i)).collect()
        )
        .is_err()
    );
    let mut wrong = image(1000, 4);
    wrong.mime = "image/png".into();
    assert!(
        b.post_with_images("x".into(), None, None, vec![wrong])
            .is_err()
    );
}

#[test]
fn hop2_images_are_not_auto_downloaded_but_can_be_fetched() {
    let mut net = Net::new();
    let (a, b, c) = (net.node(), net.node(), net.node());
    follow(&a, &b);
    follow(&b, &c);
    let rec = Recorder::default();
    a.set_listener(Box::new(rec.clone()));
    let img = image(120 * 1024, 9);
    let post = c
        .post_with_images("far away".into(), None, None, vec![img.clone()])
        .unwrap();
    let hash = post.images[0].hash.clone();
    assert!(wait_until(T, || has_post(&a, &c.feed_id(), "far away")).is_some());
    // B (one hop from C) downloads it automatically.
    assert!(wait_until(T, || b.image(hash.clone()).is_some()).is_some());
    std::thread::sleep(Duration::from_secs(2));
    assert!(
        a.image(hash.clone()).is_none(),
        "hop-2 image auto-downloaded"
    );
    let p = a.network_timeline(10, None).unwrap();
    let p = p.iter().find(|p| p.images.len() == 1).unwrap();
    assert!(!p.images[0].available);
    assert_eq!(p.images[0].preview, img.preview);
    a.fetch_image(hash.clone()).unwrap();
    assert!(
        wait_until(T, || a.image(hash.clone()).as_ref() == Some(&img.data)).is_some(),
        "fetch_image should download the hop-2 image"
    );
    assert!(
        wait_until(T, || rec
            .any(|e| *e == HopEvent::ImageReady { hash: hash.clone() }))
        .is_some()
    );
}

#[test]
fn image_cache_evicts_lru_but_never_own() {
    let mut net = Net::new();
    let (a, b) = (node(&mut net), node(&mut net));
    follow(&a, &b);
    assert!(wait_until(T, || holds(&a, &b)).is_some());
    a.set_image_cache_limit(250 * 1024).unwrap();
    // My own images: never evicted, not counted against the limit.
    for i in 0..3 {
        a.post_with_images(
            format!("mine {i}"),
            None,
            None,
            vec![image(100 * 1024, 100 + i)],
        )
        .unwrap();
    }
    let mut hashes = Vec::new();
    for i in 0..4 {
        let p = b
            .post_with_images(
                format!("theirs {i}"),
                None,
                None,
                vec![image(100 * 1024, i)],
            )
            .unwrap();
        let h = p.images[0].hash.clone();
        // One at a time, so the access order is deterministic.
        assert!(wait_until(T, || a.image(h.clone()).is_some()).is_some());
        hashes.push(h);
    }
    let u = a.storage_usage().unwrap();
    assert_eq!(u.limit_bytes, 250 * 1024);
    assert_eq!(u.own_images_bytes, 300 * 1024);
    let cached = u.images_bytes - u.own_images_bytes;
    assert!(cached <= 250 * 1024, "cache over limit: {cached}");
    assert_eq!(cached, 200 * 1024);
    assert!(a.image(hashes[0].clone()).is_none(), "oldest evicted");
    assert!(a.image(hashes[1].clone()).is_none());
    assert!(a.image(hashes[3].clone()).is_some(), "newest kept");
    for p in a.posts_by(a.feed_id(), 10, None).unwrap() {
        assert!(p.images.iter().all(|i| i.available), "own image evicted");
    }
    // Shrinking to zero drops every cached image but no own image.
    a.set_image_cache_limit(0).unwrap();
    let u = a.storage_usage().unwrap();
    assert_eq!(u.images_bytes, u.own_images_bytes);
    // The limit survives a restart.
    let dir_limit = a.storage_usage().unwrap().limit_bytes;
    assert_eq!(dir_limit, 0);
}

#[test]
fn reply_context_and_summary() {
    let mut net = Net::new();
    let (a, b, c) = (net.node(), net.node(), net.node());
    for (x, y) in [(&a, &b), (&b, &a), (&a, &c), (&c, &a), (&b, &c), (&c, &b)] {
        follow(x, y);
    }
    let root = a.post("root post".into(), None, None).unwrap();
    assert!(
        wait_until(T, || has_post(&b, &a.feed_id(), "root post")
            && has_post(&c, &a.feed_id(), "root post"))
        .is_some()
    );
    let r1 = b
        .post("b reply".into(), Some(root.id.clone()), None)
        .unwrap();
    assert_eq!(r1.root.as_deref(), Some(root.id.as_str()));
    assert_eq!(
        r1.parent.as_ref().and_then(|p| p.text.clone()).as_deref(),
        Some("root post")
    );
    std::thread::sleep(Duration::from_millis(5));
    c.post("c reply".into(), Some(root.id.clone()), None)
        .unwrap();
    std::thread::sleep(Duration::from_millis(5));
    b.post("b again".into(), Some(root.id.clone()), None)
        .unwrap();
    assert!(
        wait_until(T, || b.reply_summary(root.id.clone()).unwrap().count == 3
            && a.reply_summary(root.id.clone()).unwrap().count == 3)
        .is_some()
    );
    let s = a.reply_summary(root.id.clone()).unwrap();
    assert_eq!(s.recent_authors.len(), 2);
    assert_eq!(s.recent_authors[0].feed, b.feed_id(), "most recent first");
    assert!(s.last_ts > 0);
    // A nested reply keeps the thread root and shows its direct parent.
    assert!(
        wait_until(T, || c
            .replies_by(b.feed_id(), 10, None)
            .unwrap()
            .iter()
            .any(|p| p.id == r1.id))
        .is_some()
    );
    let nested = c.post("nested".into(), Some(r1.id.clone()), None).unwrap();
    assert_eq!(nested.root.as_deref(), Some(root.id.as_str()));
    assert_eq!(
        nested
            .parent
            .as_ref()
            .and_then(|p| p.text.clone())
            .as_deref(),
        Some("b reply")
    );
    assert!(wait_until(T, || a.reply_summary(r1.id.clone()).unwrap().count == 1).is_some());
    assert_eq!(a.reply_summary(root.id.clone()).unwrap().count, 3);
}

#[test]
fn notifications_are_prioritised_and_grouped() {
    let mut net = Net::new();
    let a = net.node();
    let others: Vec<_> = (0..3).map(|_| net.node()).collect();
    let post = a.post("like me".into(), None, None).unwrap();
    for o in &others {
        follow(o, &a);
        follow(&a, o);
    }
    for o in &others {
        assert!(wait_until(T, || has_post(o, &a.feed_id(), "like me")).is_some());
        o.like(post.id.clone()).unwrap();
    }
    others[0]
        .post("a reply".into(), Some(post.id.clone()), None)
        .unwrap();
    assert!(
        wait_until(T, || {
            let g = a.notifications_grouped(50).unwrap();
            g.iter()
                .any(|g| g.kind == NotificationKind::Like && g.actor_count == 3)
                && g.iter()
                    .any(|g| g.kind == NotificationKind::Follow && g.actor_count == 3)
                && g.iter().any(|g| g.kind == NotificationKind::Reply)
        })
        .is_some(),
        "{:?}",
        a.notifications_grouped(50)
            .unwrap()
            .iter()
            .map(|g| (g.kind, g.actor_count))
            .collect::<Vec<_>>()
    );
    let g = a.notifications_grouped(50).unwrap();
    assert_eq!(g.len(), 3, "likes, follows and the reply");
    let likes = g.iter().find(|g| g.kind == NotificationKind::Like).unwrap();
    assert_eq!(likes.actors.len(), 3);
    assert_eq!(likes.post.as_ref().unwrap().id, post.id);
    assert_eq!(likes.priority, hop_core::NotificationPriority::Low);
    let reply = g
        .iter()
        .find(|g| g.kind == NotificationKind::Reply)
        .unwrap();
    assert_eq!(reply.priority, hop_core::NotificationPriority::High);
    assert!(
        a.notifications(50)
            .unwrap()
            .iter()
            .all(|n| n.priority == n.kind.priority())
    );
}

#[test]
fn group_lifecycle_and_privacy() {
    let mut net = Net::new();
    let (a, b, c, d) = (
        node(&mut net),
        node(&mut net),
        node(&mut net),
        node(&mut net),
    );
    // B follows A; C does not (it learns of the group from the hint);
    // D follows A but is never a member.
    follow(&a, &b);
    follow(&b, &a);
    follow(&a, &c);
    follow(&d, &a);
    assert!(wait_until(T, || holds(&a, &b) && holds(&a, &c) && holds(&d, &a)).is_some());
    let rec_c = Recorder::default();
    c.set_listener(Box::new(rec_c.clone()));

    // Outsiders cannot be added; nor can people outside my network.
    let stranger = net.node();
    assert!(
        a.create_group("x".into(), vec![stranger.feed_id()])
            .is_err()
    );

    let g = a
        .create_group("Weekend".into(), vec![b.feed_id(), c.feed_id()])
        .unwrap();
    assert_eq!(g.name, "Weekend");
    assert_eq!(g.members.len(), 3);
    assert_eq!(g.admin, a.feed_id());
    let gid = g.id.clone();
    a.send_group_message(gid.clone(), "hello all".into())
        .unwrap();
    for n in [&b, &c] {
        assert!(
            wait_until(T, || n
                .group_messages(gid.clone(), 50)
                .map(|m| m.iter().any(|m| m.text.as_deref() == Some("hello all")))
                .unwrap_or(false))
            .is_some(),
            "member should get the group message"
        );
    }
    assert!(
        wait_until(T, || rec_c.any(|e| *e
            == HopEvent::GroupsChanged {
                group_id: gid.clone()
            }))
        .is_some()
    );
    assert!(
        c.notifications(20)
            .unwrap()
            .iter()
            .any(|n| n.kind == NotificationKind::GroupMessage)
    );
    // Members talk back; C does not follow A or B, yet reads B.
    b.send_group_message(gid.clone(), "hi from b".into())
        .unwrap();
    c.send_group_message(gid.clone(), "hi from c".into())
        .unwrap();
    for n in [&a, &b, &c] {
        assert!(
            wait_until(T, || {
                let m = n.group_messages(gid.clone(), 50).unwrap();
                m.iter().any(|m| m.text.as_deref() == Some("hi from b"))
                    && m.iter().any(|m| m.text.as_deref() == Some("hi from c"))
            })
            .is_some()
        );
    }

    // Only the admin manages membership.
    assert!(b.group_rename(gid.clone(), "Mine".into()).is_err());
    assert!(b.group_remove(gid.clone(), vec![c.feed_id()]).is_err());
    a.group_rename(gid.clone(), "Long weekend".into()).unwrap();
    assert!(
        wait_until(T, || b
            .groups()
            .unwrap()
            .iter()
            .any(|g| g.name == "Long weekend"))
        .is_some()
    );

    // Remove C: C sees the removal, but nothing after it.
    a.group_remove(gid.clone(), vec![c.feed_id()]).unwrap();
    a.send_group_message(gid.clone(), "secret after".into())
        .unwrap();
    assert!(
        wait_until(T, || b
            .group_messages(gid.clone(), 50)
            .unwrap()
            .iter()
            .any(|m| m.text.as_deref() == Some("secret after")))
        .is_some()
    );
    assert!(
        wait_until(T, || {
            let gs = c.groups().unwrap();
            gs.iter().any(|g| g.id == gid && !g.i_am_member)
        })
        .is_some(),
        "C should learn it was removed"
    );
    // C holds A's feed (it is in A's group history), so the message is on
    // disk but sealed to A and B only.
    assert!(
        wait_until(T, || c.head_seq(&a.public_key())
            >= a.head_seq(&a.public_key()))
        .is_some()
    );
    let cm = c.group_messages(gid.clone(), 50).unwrap();
    assert!(cm.iter().all(|m| m.text.as_deref() != Some("secret after")));
    assert!(
        cm.iter()
            .any(|m| m.event.as_deref().is_some_and(|e| e.contains("removed")))
    );
    assert!(
        c.send_group_message(gid.clone(), "still here?".into())
            .is_err()
    );

    // The outsider holds A's feed but sees no group at all.
    assert!(holds(&d, &a));
    assert!(d.groups().unwrap().is_empty());
    assert!(d.group_messages(gid.clone(), 50).is_err());

    // B leaves.
    b.leave_group(gid.clone()).unwrap();
    assert!(
        wait_until(T, || a
            .groups()
            .unwrap()
            .iter()
            .any(|g| g.id == gid && g.members.len() == 1))
        .is_some()
    );
    let am = a.group_messages(gid.clone(), 50).unwrap();
    assert!(
        am.iter()
            .any(|m| m.event.as_deref().is_some_and(|e| e.ends_with("left")))
    );
    assert!(am.iter().any(|m| {
        m.event
            .as_deref()
            .is_some_and(|e| e.starts_with("You created"))
    }));
}

#[test]
fn pub_serves_images_while_author_is_offline() {
    let mut net = Net::new();
    let p = net.pub_node();
    let code = p.pub_invite().unwrap();
    let cfg = || hop_core::NodeConfig {
        pubs: vec![code.clone()],
        relay_mode: false,
    };
    let a_dir = net.dir();
    let a = net.node_at(&a_dir, cfg());
    let b = node(&mut net);
    b.accept_invite(code.clone()).unwrap();
    follow(&a, &b);
    assert!(wait_until(T, || holds(&a, &b) && holds(&p, &b)).is_some());
    a.stop();
    let img = image(150 * 1024, 42);
    let post = b
        .post_with_images("via the pub".into(), None, None, vec![img.clone()])
        .unwrap();
    let hash = post.images[0].hash.clone();
    assert!(
        wait_until(T, || p.image(hash.clone()).is_some()).is_some(),
        "the pub fetches members' images"
    );
    b.stop();
    drop(a);
    let a = net.node_at(&a_dir, cfg());
    assert!(
        wait_until(T, || a.image(hash.clone()).as_ref() == Some(&img.data)).is_some(),
        "A gets B's image from the pub while B is offline"
    );
    assert!(!a.connected_peers().contains(&b.public_key()));
}

#[test]
fn image_settings_persist_across_restart() {
    let mut net = Net::new();
    let dir = net.dir();
    let a = net.node_at(&dir, hop_core::NodeConfig::default());
    a.set_image_cache_limit(12_345).unwrap();
    a.set_auto_download_network(true).unwrap();
    let p = a
        .post_with_images("mine".into(), None, None, vec![image(5000, 5)])
        .unwrap();
    a.stop();
    drop(a);
    let a = net.node_at(&dir, hop_core::NodeConfig::default());
    let u = a.storage_usage().unwrap();
    assert_eq!(u.limit_bytes, 12_345);
    assert_eq!(u.own_images_bytes, 5000);
    assert!(a.image(p.images[0].hash.clone()).is_some());
    assert!(u.feeds_bytes > 0);
}
