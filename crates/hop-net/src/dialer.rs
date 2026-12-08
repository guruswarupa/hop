//! Accepting connections and the peer manager (who to dial, limits,
//! rotation, back-off).

use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use hop_proto::PublicKey;
use iroh::EndpointAddr;
use iroh::endpoint::Incoming;

use crate::conn;
use crate::shared::{Backoff, Shared, add, lock};

impl Shared {
    pub(crate) async fn accept_loop(self: Arc<Self>) {
        loop {
            let incoming = tokio::select! {
                _ = self.cancel.cancelled() => return,
                i = self.endpoint.accept() => i,
            };
            let Some(incoming) = incoming else {
                return;
            };
            if self.inbound_count() >= self.cfg.max_inbound {
                tracing::debug!("inbound limit reached; refusing");
                incoming.refuse();
                continue;
            }
            tokio::spawn(self.clone().handle_incoming(incoming));
        }
    }

    async fn handle_incoming(self: Arc<Self>, incoming: Incoming) {
        let Ok(accepting) = incoming.accept() else {
            return;
        };
        let timeout = self.cfg.hello_timeout;
        let conn = match tokio::time::timeout(timeout, accepting).await {
            Ok(Ok(c)) => c,
            Ok(Err(e)) => {
                tracing::debug!("incoming handshake failed: {e}");
                return;
            }
            Err(_) => return,
        };
        if conn.alpn() != hop_proto::wire::ALPN {
            conn.close(1u32.into(), b"bad alpn");
            return;
        }
        let remote = PublicKey(*conn.remote_id().as_bytes());
        if remote == self.me || self.store().is_blocked(&remote).unwrap_or(false) {
            conn.close(3u32.into(), b"refused");
            return;
        }
        let (send, recv) = match tokio::time::timeout(timeout, conn.accept_bi()).await {
            Ok(Ok(s)) => s,
            _ => {
                conn.close(1u32.into(), b"no stream");
                return;
            }
        };
        add(&self.stats.conns_accepted, 1);
        conn::run(self, conn, send, recv, false).await;
    }

    /// Dial candidates in priority order: pubs, pending inviters, DM
    /// recipients, hop 1, DM correspondents, hop 2 (shuffled).
    fn candidates(&self) -> Vec<PublicKey> {
        let store = self.store();
        let mut out: Vec<PublicKey> = Vec::new();
        let mut seen = HashSet::new();
        let blocked = store.blocked_by_me().unwrap_or_default();
        let mut push = |pk: PublicKey, out: &mut Vec<PublicKey>| {
            if pk != self.me && !blocked.contains(&pk) && seen.insert(pk) {
                out.push(pk);
            }
        };
        for pk in lock(&self.urgent).drain(..) {
            push(pk, &mut out);
        }
        for (pk, _) in store.pubs().unwrap_or_default() {
            push(pk, &mut out);
        }
        for (pk, _) in store.pending_accepts().unwrap_or_default() {
            push(pk, &mut out);
        }
        for pk in store.dm_recipients().unwrap_or_default() {
            push(pk, &mut out);
        }
        let hops = store.hops().unwrap_or_default();
        drop(store);
        for pk in hops.at(1) {
            push(pk, &mut out);
        }
        let repl = self.repl_list();
        let mut hop2 = hops.at(2);
        shuffle(&mut hop2);
        for pk in repl.into_iter().filter(|p| hops.get(p).is_none()) {
            push(pk, &mut out);
        }
        for pk in hop2 {
            push(pk, &mut out);
        }
        out
    }

    fn ready(&self, pk: &PublicKey, now: Instant) -> bool {
        lock(&self.backoff).get(pk).is_none_or(|b| b.next <= now)
    }

    fn record_failure(&self, pk: PublicKey) {
        let mut b = lock(&self.backoff);
        let e = b.entry(pk).or_insert(Backoff {
            failures: 0,
            next: Instant::now(),
        });
        e.failures = e.failures.saturating_add(1);
        let base = self.cfg.backoff_min.as_millis() as u64;
        let exp = base.saturating_mul(1u64 << e.failures.min(16));
        let capped = exp.min(self.cfg.backoff_max.as_millis() as u64);
        // ±25% jitter.
        let jitter = rand::random_range(0..=capped / 2);
        let delay = capped - capped / 4 + jitter;
        e.next = Instant::now() + Duration::from_millis(delay);
    }

    pub(crate) async fn dialer_loop(self: Arc<Self>) {
        let mut tick = tokio::time::interval(self.cfg.tick);
        let mut last_rotate = Instant::now();
        loop {
            tokio::select! {
                _ = self.cancel.cancelled() => return,
                _ = tick.tick() => {}
                _ = self.dial_notify.notified() => {}
            }
            self.publish_own_addr();
            let now = Instant::now();
            let candidates = self.candidates();
            let mut outbound = self.outbound_count() + lock(&self.dialing).len();
            let mut waiting = 0usize;
            for pk in candidates {
                if self.is_connected(&pk) || lock(&self.dialing).contains(&pk) {
                    continue;
                }
                if !self.ready(&pk, now) {
                    continue;
                }
                if outbound >= self.cfg.max_outbound {
                    waiting += 1;
                    continue;
                }
                outbound += 1;
                lock(&self.dialing).insert(pk);
                tokio::spawn(self.clone().dial(pk));
            }
            // Rotation: at capacity with peers waiting, drop the oldest
            // ordinary outbound connection so others get a turn.
            if waiting > 0 && last_rotate.elapsed() >= self.cfg.rotate_every {
                last_rotate = Instant::now();
                let pubs: HashSet<PublicKey> = self
                    .store()
                    .pubs()
                    .unwrap_or_default()
                    .into_iter()
                    .map(|(p, _)| p)
                    .collect();
                let victim = self
                    .peers()
                    .into_iter()
                    .filter(|p| {
                        p.outbound && !pubs.contains(&p.remote) && !p.is_pub.load(Ordering::Relaxed)
                    })
                    .min_by_key(|p| p.since);
                if let Some(v) = victim {
                    tracing::debug!(peer = ?v.remote, "rotating connection");
                    // Do not redial it immediately.
                    self.record_failure(v.remote);
                    v.cancel.cancel();
                    v.conn.close(4u32.into(), b"rotate");
                }
            }
        }
    }

    async fn dial(self: Arc<Self>, pk: PublicKey) {
        let res = self.dial_inner(pk).await;
        lock(&self.dialing).remove(&pk);
        match res {
            Ok((conn, send, recv)) => {
                add(&self.stats.dials_ok, 1);
                lock(&self.backoff).remove(&pk);
                conn::run(self, conn, send, recv, true).await;
            }
            Err(e) => {
                add(&self.stats.dials_failed, 1);
                tracing::debug!(peer = ?pk, "dial failed: {e}");
                self.record_failure(pk);
            }
        }
    }

    async fn dial_inner(
        &self,
        pk: PublicKey,
    ) -> Result<
        (
            iroh::endpoint::Connection,
            iroh::endpoint::SendStream,
            iroh::endpoint::RecvStream,
        ),
        String,
    > {
        let id = iroh::PublicKey::from_bytes(pk.as_bytes()).map_err(|e| e.to_string())?;
        let addr = EndpointAddr::new(id);
        let conn = tokio::time::timeout(
            self.cfg.dial_timeout,
            self.endpoint.connect(addr, hop_proto::wire::ALPN),
        )
        .await
        .map_err(|_| "dial timeout".to_string())?
        .map_err(|e| e.to_string())?;
        let (send, recv) = tokio::time::timeout(self.cfg.dial_timeout, conn.open_bi())
            .await
            .map_err(|_| "open stream timeout".to_string())?
            .map_err(|e| e.to_string())?;
        Ok((conn, send, recv))
    }
}

fn shuffle<T>(v: &mut [T]) {
    for i in (1..v.len()).rev() {
        let j = rand::random_range(0..=i);
        v.swap(i, j);
    }
}
