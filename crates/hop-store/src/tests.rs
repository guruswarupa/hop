use super::*;
use hop_proto::{Content, Identity, Message, dm};
use proptest::prelude::*;

fn post(text: &str) -> Content {
    Content::Post {
        text: text.into(),
        reply_to: None,
        root: None,
        quote: None,
    }
}

fn store() -> (Identity, Store) {
    let id = Identity::generate();
    let s = Store::open_in_memory(id.clone()).unwrap();
    (id, s)
}

/// A detached author that builds a valid chain outside any store.
struct Author {
    id: Identity,
    seq: u64,
    prev: Option<Hash>,
}

impl Author {
    fn new() -> Self {
        Author {
            id: Identity::generate(),
            seq: 0,
            prev: None,
        }
    }
    fn pk(&self) -> PublicKey {
        self.id.public()
    }
    fn next(&mut self, c: Content) -> Message {
        self.seq += 1;
        let m = Message::create(&self.id, self.seq, self.prev, 1_000 + self.seq as i64, c).unwrap();
        self.prev = Some(m.id);
        m
    }
}

#[test]
fn migrations_idempotent_and_persistent() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db.sqlite");
    let id = Identity::generate();
    {
        let mut s = Store::open(&path, id.clone()).unwrap();
        assert_eq!(s.schema_version().unwrap(), 1);
        s.publish(post("persist me")).unwrap();
    }
    let s = Store::open(&path, id.clone()).unwrap();
    assert_eq!(s.schema_version().unwrap(), 1);
    assert_eq!(s.head(&id.public()).unwrap().unwrap().0, 1);
    assert_eq!(s.posts_by(&id.public(), false, 10, None).unwrap().len(), 1);
}

#[test]
fn ingest_chain_and_duplicates() {
    let (_, mut s) = store();
    let mut b = Author::new();
    let m1 = b.next(post("one"));
    let m2 = b.next(post("two"));
    assert!(s.ingest(&m1.raw).unwrap().new);
    assert!(!s.ingest(&m1.raw).unwrap().new);
    assert!(s.ingest(&m2.raw).unwrap().new);
    assert_eq!(s.head(&b.pk()).unwrap().unwrap().0, 2);
    assert_eq!(s.messages_from(&b.pk(), 1, 10, 1 << 20).unwrap().len(), 2);
    assert_eq!(
        s.messages_from(&b.pk(), 2, 10, 1 << 20).unwrap(),
        vec![m2.raw]
    );
}

#[test]
fn gap_rejected() {
    let (_, mut s) = store();
    let mut b = Author::new();
    let _m1 = b.next(post("one"));
    let m2 = b.next(post("two"));
    assert!(matches!(
        s.ingest(&m2.raw),
        Err(StoreError::Rejected(Reject::Gap { have: 0, got: 2 }))
    ));
}

#[test]
fn prev_mismatch_rejected() {
    let (_, mut s) = store();
    let b = Identity::generate();
    let m1 = Message::create(&b, 1, None, 1, post("one")).unwrap();
    let bogus = Message::create(&b, 2, Some(Hash::of(b"nope")), 2, post("two")).unwrap();
    s.ingest(&m1.raw).unwrap();
    assert!(matches!(
        s.ingest(&bogus.raw),
        Err(StoreError::Rejected(Reject::PrevMismatch))
    ));
    assert_eq!(s.head(&b.public()).unwrap().unwrap().0, 1);
}

#[test]
fn tampered_rejected_store_unchanged() {
    let (_, mut s) = store();
    let mut b = Author::new();
    let m1 = b.next(post("hello"));
    let mut raw = m1.raw.clone();
    let n = raw.len();
    raw[n - 70] ^= 1;
    assert!(matches!(s.ingest(&raw), Err(StoreError::Invalid(_))));
    assert_eq!(s.message_count().unwrap(), 0);
}

#[test]
fn fork_detected_and_feed_frozen() {
    let (_, mut s) = store();
    let b = Identity::generate();
    let m1 = Message::create(&b, 1, None, 1, post("one")).unwrap();
    let m2 = Message::create(&b, 2, Some(m1.id), 2, post("two")).unwrap();
    let m2b = Message::create(&b, 2, Some(m1.id), 2, post("other two")).unwrap();
    let m3 = Message::create(&b, 3, Some(m2.id), 3, post("three")).unwrap();
    s.ingest(&m1.raw).unwrap();
    s.ingest(&m2.raw).unwrap();
    assert!(matches!(
        s.ingest(&m2b.raw),
        Err(StoreError::Rejected(Reject::ForkDetected(2)))
    ));
    assert_eq!(s.fork_count().unwrap(), 1);
    assert_eq!(s.head(&b.public()).unwrap().unwrap().2, Some(2));
    // Replication past the fork point stops.
    assert!(matches!(
        s.ingest(&m3.raw),
        Err(StoreError::Rejected(Reject::Forked(2)))
    ));
    // Known messages are still recognised as duplicates.
    assert!(!s.ingest(&m1.raw).unwrap().new);
}

#[test]
fn fork_detected_in_batch() {
    let (_, mut s) = store();
    let b = Identity::generate();
    let m1 = Message::create(&b, 1, None, 1, post("one")).unwrap();
    let m1b = Message::create(&b, 1, None, 1, post("uno")).unwrap();
    let res = s.ingest_batch(&[m1.raw.clone(), m1b.raw.clone(), vec![1, 2, 3]]);
    assert!(res[0].is_ok());
    assert!(matches!(
        res[1],
        Err(StoreError::Rejected(Reject::ForkDetected(1)))
    ));
    assert!(matches!(res[2], Err(StoreError::Invalid(_))));
    assert_eq!(s.fork_count().unwrap(), 1);
}

#[test]
fn hops_follow_unfollow_block() {
    let (_me, mut s) = store();
    let mut b = Author::new();
    let mut c = Author::new();
    let d = Author::new();
    s.publish(Content::Follow { feed: b.pk() }).unwrap();
    s.ingest(&b.next(Content::Follow { feed: c.pk() }).raw)
        .unwrap();
    s.ingest(&c.next(Content::Follow { feed: d.pk() }).raw)
        .unwrap();
    let h = s.hops().unwrap();
    assert_eq!(h.get(&s.me()), Some(0));
    assert_eq!(h.get(&b.pk()), Some(1));
    assert_eq!(h.get(&c.pk()), Some(2));
    assert_eq!(h.get(&d.pk()), None, "hop 3 must not be replicated");
    let set = s.replication_set(100).unwrap();
    assert!(set.contains(&c.pk()) && !set.contains(&d.pk()));

    // B unfollows C: C drops out.
    s.ingest(&b.next(Content::Unfollow { feed: c.pk() }).raw)
        .unwrap();
    assert_eq!(s.hops().unwrap().get(&c.pk()), None);
    s.ingest(&b.next(Content::Follow { feed: c.pk() }).raw)
        .unwrap();
    assert_eq!(s.hops().unwrap().get(&c.pk()), Some(2));

    // I block C: gone from hops and replication even though B follows C.
    s.publish(Content::Block { feed: c.pk() }).unwrap();
    assert!(s.is_blocked(&c.pk()).unwrap());
    assert_eq!(s.hops().unwrap().get(&c.pk()), None);
    assert!(!s.replication_set(100).unwrap().contains(&c.pk()));
    s.publish(Content::Unblock { feed: c.pk() }).unwrap();
    assert_eq!(s.hops().unwrap().get(&c.pk()), Some(2));

    // I unfollow B: B and C gone.
    s.publish(Content::Unfollow { feed: b.pk() }).unwrap();
    let h = s.hops().unwrap();
    assert_eq!(h.map.len(), 1);
}

#[test]
fn pub_follow_edges_ignored() {
    let (_, mut s) = store();
    let mut pubf = Author::new();
    let x = Author::new();
    s.publish(Content::Follow { feed: pubf.pk() }).unwrap();
    s.ingest(&pubf.next(Content::Follow { feed: x.pk() }).raw)
        .unwrap();
    assert_eq!(s.hops().unwrap().get(&x.pk()), Some(2));
    let r = s
        .ingest(
            &pubf
                .next(Content::Profile {
                    display_name: Some("pub".into()),
                    bio: None,
                    is_pub: true,
                })
                .raw,
        )
        .unwrap();
    assert!(r.graph_changed);
    assert_eq!(s.hops().unwrap().get(&x.pk()), None);
    assert_eq!(s.hops().unwrap().get(&pubf.pk()), Some(1));
}

#[test]
fn replication_set_includes_pubs_and_correspondents() {
    let (_, mut s) = store();
    let p = Identity::generate().public();
    let c = Identity::generate().public();
    s.add_pub(&p, Some(b"addr")).unwrap();
    s.add_correspondent(&c).unwrap();
    let set = s.replication_set(100).unwrap();
    assert_eq!(set[0], s.me());
    assert!(set.contains(&p) && set.contains(&c));
    assert_eq!(s.replication_set(1).unwrap(), vec![s.me()]);
}

#[test]
fn likes_replies_reposts_notifications_and_thread() {
    let (_me, mut s) = store();
    let mut b = Author::new();
    let mine = s.publish(post("my post")).unwrap();
    s.ingest(&b.next(Content::Like { target: mine.id }).raw)
        .unwrap();
    let reply = b.next(Content::Post {
        text: "nice".into(),
        reply_to: Some(mine.id),
        root: Some(mine.id),
        quote: None,
    });
    s.ingest(&reply.raw).unwrap();
    s.ingest(&b.next(Content::Repost { target: mine.id }).raw)
        .unwrap();
    s.ingest(&b.next(Content::Follow { feed: s.me() }).raw)
        .unwrap();
    let mention = format!("hi @{}", names::handle(&s.me()));
    s.ingest(&b.next(post(&mention)).raw).unwrap();
    // Not a mention: handle followed by more handle characters.
    s.ingest(&b.next(post(&format!("{mention}x"))).raw).unwrap();

    let st = s.post_stats(&mine.id).unwrap();
    assert_eq!((st.like_count, st.reply_count, st.repost_count), (1, 1, 1));
    assert!(!st.liked_by_me);
    let replies = s.replies_to(&mine.id, 10).unwrap();
    assert_eq!(replies.len(), 1);
    assert_eq!(replies[0].id, reply.id);

    let n = s.notifications(50).unwrap();
    let kinds: Vec<_> = n.iter().map(|n| n.kind).collect();
    for k in [
        NotifKind::Like,
        NotifKind::Reply,
        NotifKind::Repost,
        NotifKind::Follow,
        NotifKind::Mention,
    ] {
        assert!(kinds.contains(&k), "{k:?} missing in {kinds:?}");
    }
    assert_eq!(n.len(), 5);
    assert_eq!(s.unread_notifications().unwrap(), 5);
    s.mark_notifications_read().unwrap();
    assert_eq!(s.unread_notifications().unwrap(), 0);

    // Unlike.
    s.ingest(&b.next(Content::Unlike { target: mine.id }).raw)
        .unwrap();
    assert_eq!(s.post_stats(&mine.id).unwrap().like_count, 0);
    // My like.
    s.publish(Content::Like { target: reply.id }).unwrap();
    assert!(s.post_stats(&reply.id).unwrap().liked_by_me);
    assert_eq!(s.likes_by(&s.me(), 10, None).unwrap().len(), 1);
}

#[test]
fn delete_only_by_author() {
    let (_, mut s) = store();
    let mut b = Author::new();
    let mut c = Author::new();
    let p = b.next(post("deletable"));
    s.ingest(&p.raw).unwrap();
    s.ingest(&c.next(Content::Delete { target: p.id }).raw)
        .unwrap();
    assert!(!s.post(&p.id).unwrap().unwrap().deleted);
    s.ingest(&b.next(Content::Delete { target: p.id }).raw)
        .unwrap();
    let row = s.post(&p.id).unwrap().unwrap();
    assert!(row.deleted && row.text.is_none());
}

#[test]
fn timeline_with_reposts_and_paging() {
    let (_, mut s) = store();
    let mut b = Author::new();
    let mut c = Author::new();
    let cp = c.next(post("c post"));
    s.ingest(&cp.raw).unwrap();
    for i in 0..5 {
        s.ingest(&b.next(post(&format!("b{i}"))).raw).unwrap();
    }
    s.ingest(&b.next(Content::Repost { target: cp.id }).raw)
        .unwrap();
    let tl = s.timeline(&[b.pk()], true, 3, None).unwrap();
    assert_eq!(tl.len(), 3);
    assert_eq!(tl[0].post, cp.id);
    assert_eq!(tl[0].reposted_by, Some(b.pk()));
    let rest = s
        .timeline(&[b.pk()], true, 10, Some(tl[2].sort_ts))
        .unwrap();
    assert_eq!(rest.len(), 3);
    let no_reposts = s.timeline(&[b.pk()], false, 10, None).unwrap();
    assert_eq!(no_reposts.len(), 5);
}

#[test]
fn dms_trial_decrypt() {
    let (me, mut s) = store();
    let a = Identity::generate();
    let eve = Identity::generate();
    let env = dm::seal(&a, &me.public(), "hello me").unwrap();
    let m = Message::create(&a, 1, None, 5, Content::Dm { envelope: env }).unwrap();
    let r = s.ingest(&m.raw).unwrap();
    assert_eq!(r.dm_with, Some(a.public()));
    assert!(s.correspondents().unwrap().contains(&a.public()));
    // A DM between others is stored as a message but not readable.
    let env2 = dm::seal(&a, &eve.public(), "not for you").unwrap();
    let m2 = Message::create(&a, 2, Some(m.id), 6, Content::Dm { envelope: env2 }).unwrap();
    assert_eq!(s.ingest(&m2.raw).unwrap().dm_with, None);

    let sent = dm::seal(&me, &a.public(), "hi back").unwrap();
    s.publish(Content::Dm { envelope: sent }).unwrap();
    let conv = s.conversations().unwrap();
    assert_eq!(conv.len(), 1);
    assert_eq!(conv[0].peer, a.public());
    assert_eq!(conv[0].last_text, "hi back");
    assert_eq!(conv[0].unread, 1);
    let msgs = s.dm_messages(&a.public(), 10).unwrap();
    assert_eq!(msgs.len(), 2);
    assert!(!msgs[0].from_me && msgs[1].from_me);
    s.mark_dms_read(&a.public()).unwrap();
    assert_eq!(s.conversations().unwrap()[0].unread, 0);
    assert_eq!(s.dm_recipients().unwrap(), vec![a.public()]);
    assert_eq!(s.my_dms_to(&a.public(), 5).unwrap().len(), 1);
}

#[test]
fn profiles_search_and_invites() {
    let (_, mut s) = store();
    let mut b = Author::new();
    s.ingest(
        &b.next(Content::Profile {
            display_name: Some("Ada 100%".into()),
            bio: Some("math".into()),
            is_pub: false,
        })
        .raw,
    )
    .unwrap();
    s.ingest(&b.next(post("analytical engine")).raw).unwrap();
    assert_eq!(s.search_people("ada", 10).unwrap(), vec![b.pk()]);
    assert_eq!(s.search_people("100%", 10).unwrap(), vec![b.pk()]);
    assert!(s.search_people("zzz%_", 10).unwrap().is_empty());
    let handle = names::handle(&b.pk());
    assert_eq!(
        s.search_people(&format!("@{handle}"), 10).unwrap(),
        vec![b.pk()]
    );
    assert_eq!(s.search_posts("ENGINE", 10).unwrap().len(), 1);
    let p = s.profile(&b.pk()).unwrap();
    assert_eq!(p.display_name.as_deref(), Some("Ada 100%"));
    assert_eq!(p.posts_count, 1);

    s.publish(Content::Invite { nonce: [9; 16] }).unwrap();
    assert!(s.has_invite(&[9; 16]).unwrap());
    assert!(!s.has_invite(&[8; 16]).unwrap());
    // Invites recorded in someone else's feed are not mine.
    s.ingest(&b.next(Content::Invite { nonce: [7; 16] }).raw)
        .unwrap();
    assert!(!s.has_invite(&[7; 16]).unwrap());
}

#[test]
fn prune_removes_feed_but_keeps_my_dms() {
    let (me, mut s) = store();
    let a = Identity::generate();
    let env = dm::seal(&a, &me.public(), "keep").unwrap();
    let m = Message::create(&a, 1, None, 5, Content::Dm { envelope: env }).unwrap();
    s.ingest(&m.raw).unwrap();
    let m2 = Message::create(&a, 2, Some(m.id), 6, post("x")).unwrap();
    s.ingest(&m2.raw).unwrap();
    s.prune_feed(&a.public()).unwrap();
    assert!(s.head(&a.public()).unwrap().is_none());
    assert!(s.posts_by(&a.public(), false, 10, None).unwrap().is_empty());
    assert_eq!(s.dm_messages(&a.public(), 10).unwrap().len(), 1);
    // Re-ingest works from scratch.
    s.ingest(&m.raw).unwrap();
    s.prune_feed(&s.me()).unwrap(); // no-op on my own feed
}

#[test]
fn local_tables() {
    let (_, mut s) = store();
    let p = Identity::generate().public();
    s.add_pub(&p, None).unwrap();
    s.add_pub(&p, Some(b"x")).unwrap();
    s.add_pub(&p, None).unwrap();
    assert_eq!(s.pubs().unwrap(), vec![(p, Some(b"x".to_vec()))]);
    assert!(s.is_pub(&p).unwrap());
    s.remove_pub(&p).unwrap();
    assert!(s.pubs().unwrap().is_empty());
    s.add_pending_accept(&p, &[1; 16]).unwrap();
    assert_eq!(s.pending_accepts().unwrap(), vec![(p, [1; 16])]);
    assert!(s.remove_pending_accept(&p, &[1; 16]).unwrap());
    s.meta_set("k", b"v").unwrap();
    assert_eq!(s.meta_get("k").unwrap(), Some(b"v".to_vec()));
    s.meta_delete("k").unwrap();
    assert_eq!(s.meta_get("k").unwrap(), None);
    s.set_addr(&p, b"a").unwrap();
    assert_eq!(s.addrs().unwrap().len(), 1);
}

#[test]
fn future_timestamps_clamped() {
    let (_, mut s) = store();
    let b = Identity::generate();
    let m = Message::create(&b, 1, None, i64::MAX, post("from the future")).unwrap();
    s.ingest(&m.raw).unwrap();
    let row = s.post(&m.id).unwrap().unwrap();
    assert!(row.sort_ts <= hop_proto::now_ms());
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(300))]

    /// Arbitrary bytes, truncations and bit flips of valid messages never
    /// panic and never corrupt the store.
    #[test]
    fn ingest_garbage_never_panics(
        garbage in proptest::collection::vec(proptest::collection::vec(any::<u8>(), 0..300), 0..10),
        flips in proptest::collection::vec((any::<usize>(), any::<u8>()), 0..5),
    ) {
        let (_, mut s) = store();
        let b = Identity::generate();
        let m1 = Message::create(&b, 1, None, 1, post("seed")).unwrap();
        let m2 = Message::create(&b, 2, Some(m1.id), 2, post("next")).unwrap();
        s.ingest(&m1.raw).unwrap();
        let mut bad = m2.raw.clone();
        for (p, v) in &flips {
            let i = p % bad.len();
            bad[i] = *v;
        }
        let mut batch = garbage.clone();
        batch.push(bad.clone());
        batch.push(m2.raw[..m2.raw.len() / 2].to_vec());
        let _ = s.ingest_batch(&batch);
        for g in &garbage {
            let _ = s.ingest(g);
        }
        let head = s.head(&b.public()).unwrap().unwrap();
        // Head is either still 1, or 2 with the genuine message (flips may be no-ops).
        prop_assert!(head.0 == 1 || head.1 == m2.id);
        prop_assert!(s.fork_count().unwrap() == 0);
    }

    /// Random interleavings of a valid chain converge to the full chain.
    #[test]
    fn out_of_order_delivery_converges(order in Just((0..12usize).collect::<Vec<_>>()).prop_shuffle()) {
        let (_, mut s) = store();
        let mut b = Author::new();
        let msgs: Vec<Message> = (0..12).map(|i| b.next(post(&format!("m{i}")))).collect();
        // Deliver in random order, retrying the rejected ones (as sync would).
        let mut pending: Vec<usize> = order;
        for _ in 0..12 {
            pending.retain(|i| s.ingest(&msgs[*i].raw).is_err());
        }
        prop_assert!(pending.is_empty());
        prop_assert_eq!(s.head(&b.pk()).unwrap().unwrap().0, 12);
    }
}
