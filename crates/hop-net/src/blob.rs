//! Blob transfer over `hop/blob/1`: serving held blobs, and a fetcher that
//! downloads requested blobs from whoever has them.
//!
//! Fetching: each wanted hash is tried against candidate peers in order —
//! the posts' authors if connected, every connected sync peer, then the
//! authors by dialing. Every response is size-bounded, timed out and
//! verified against the blake3 hash before it is stored. Hashes that no
//! peer could serve are retried when peers connect (and with back-off 2, 4, 8 … s), up to
//! a bounded number of rounds.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use hop_proto::PublicKey;
use hop_proto::blob::{ALPN, BlobRequest, BlobResponse, MAX_BLOB, MAX_HEADER};
use iroh::EndpointAddr;
use iroh::endpoint::{Connection, RecvStream};
use tokio::sync::{Semaphore, mpsc};

use crate::NetEvent;
use crate::shared::{Shared, add, lock};

/// Concurrent downloads.
const FETCH_PARALLEL: usize = 4;
/// Concurrent requests served per connection.
const SERVE_PER_CONN: usize = 4;
/// Inbound blob connections served at once.
pub(crate) const MAX_BLOB_CONNS: usize = 16;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(20);
/// How often due retries are checked.
const RETRY_TICK: Duration = Duration::from_secs(1);
/// Back-off after a failed round: 2 s, 4 s, 8 s, … (peers that replicate the
/// author usually fetch the image within seconds and can then serve it).
const RETRY_BASE: Duration = Duration::from_secs(2);
const MAX_ROUNDS: u32 = 6;
/// Peers tried per round.
const MAX_CANDIDATES: usize = 6;

#[derive(Default)]
pub(crate) struct BlobStats {
    pub served: AtomicU64,
    pub served_bytes: AtomicU64,
    pub fetched: AtomicU64,
    pub fetched_bytes: AtomicU64,
    pub fetch_failed: AtomicU64,
    pub inbound_conns: AtomicUsize,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BlobStatsSnapshot {
    pub served: u64,
    pub served_bytes: u64,
    pub fetched: u64,
    pub fetched_bytes: u64,
    pub fetch_failed: u64,
}

impl BlobStats {
    pub fn snapshot(&self) -> BlobStatsSnapshot {
        let l = |a: &AtomicU64| a.load(Ordering::Relaxed);
        BlobStatsSnapshot {
            served: l(&self.served),
            served_bytes: l(&self.served_bytes),
            fetched: l(&self.fetched),
            fetched_bytes: l(&self.fetched_bytes),
            fetch_failed: l(&self.fetch_failed),
        }
    }
}

/// A blob someone asked for.
#[derive(Clone, Debug)]
pub(crate) struct Want {
    pub max_size: u32,
    /// Peers likely to hold it (authors of posts carrying it).
    pub hints: Vec<PublicKey>,
    pub rounds: u32,
    pub next_try: Instant,
}

pub(crate) struct Fetcher {
    pub queue: mpsc::UnboundedSender<[u8; 32]>,
    pub wants: std::sync::Mutex<HashMap<[u8; 32], Want>>,
    pub inflight: std::sync::Mutex<HashSet<[u8; 32]>>,
    pub conns: std::sync::Mutex<HashMap<PublicKey, Connection>>,
}

impl Fetcher {
    pub fn new() -> (Fetcher, mpsc::UnboundedReceiver<[u8; 32]>) {
        let (tx, rx) = mpsc::unbounded_channel();
        (
            Fetcher {
                queue: tx,
                wants: Default::default(),
                inflight: Default::default(),
                conns: Default::default(),
            },
            rx,
        )
    }
}

async fn read_header(recv: &mut RecvStream) -> Result<Vec<u8>, String> {
    let mut len = [0u8; 4];
    recv.read_exact(&mut len).await.map_err(|e| e.to_string())?;
    let len = u32::from_be_bytes(len) as usize;
    if len > MAX_HEADER {
        return Err("header too large".into());
    }
    let mut buf = vec![0u8; len];
    recv.read_exact(&mut buf).await.map_err(|e| e.to_string())?;
    Ok(buf)
}

impl Shared {
    // ------------------------------------------------------------- serving

    pub(crate) async fn serve_blobs(self: Arc<Self>, conn: Connection) {
        let remote = PublicKey(*conn.remote_id().as_bytes());
        if self
            .blob_stats
            .inbound_conns
            .fetch_add(1, Ordering::Relaxed)
            >= MAX_BLOB_CONNS
        {
            self.blob_stats
                .inbound_conns
                .fetch_sub(1, Ordering::Relaxed);
            conn.close(5u32.into(), b"busy");
            return;
        }
        let sem = Arc::new(Semaphore::new(SERVE_PER_CONN));
        loop {
            let stream = tokio::select! {
                _ = self.cancel.cancelled() => break,
                s = tokio::time::timeout(Duration::from_secs(60), conn.accept_bi()) => s,
            };
            let Ok(Ok((mut send, mut recv))) = stream else {
                break;
            };
            let Ok(permit) = sem.clone().try_acquire_owned() else {
                if let Ok(b) = BlobResponse::Busy.encode() {
                    let _ = send.write_all(&b).await;
                }
                let _ = send.finish();
                continue;
            };
            let me = self.clone();
            tokio::spawn(async move {
                let _permit = permit;
                let res = tokio::time::timeout(REQUEST_TIMEOUT, async {
                    let hdr = read_header(&mut recv).await?;
                    let BlobRequest::Get { hash } =
                        BlobRequest::decode(&hdr).map_err(|e| e.to_string())?;
                    let bytes = me.blobs().get(&hash);
                    match bytes {
                        Some(b) if b.len() <= MAX_BLOB => {
                            let h = BlobResponse::Found {
                                size: b.len() as u32,
                            }
                            .encode()
                            .map_err(|e| e.to_string())?;
                            send.write_all(&h).await.map_err(|e| e.to_string())?;
                            send.write_all(&b).await.map_err(|e| e.to_string())?;
                            add(&me.blob_stats.served, 1);
                            add(&me.blob_stats.served_bytes, b.len() as u64);
                        }
                        _ => {
                            let h = BlobResponse::NotFound.encode().map_err(|e| e.to_string())?;
                            send.write_all(&h).await.map_err(|e| e.to_string())?;
                        }
                    }
                    send.finish().map_err(|e| e.to_string())?;
                    // Let the data drain before the stream is dropped.
                    let _ = send.stopped().await;
                    Ok::<(), String>(())
                })
                .await;
                if let Ok(Err(e)) = res {
                    tracing::debug!(?remote, "blob request failed: {e}");
                }
            });
        }
        self.blob_stats
            .inbound_conns
            .fetch_sub(1, Ordering::Relaxed);
    }

    // ------------------------------------------------------------- fetching

    /// Ask for a blob. `hints` are peers likely to have it.
    pub(crate) fn want_blob(&self, hash: [u8; 32], max_size: u32, hints: Vec<PublicKey>) {
        if self.blobs().has(&hash) {
            self.emit(NetEvent::BlobReady { hash });
            return;
        }
        {
            let mut wants = lock(&self.fetcher.wants);
            let w = wants.entry(hash).or_insert(Want {
                max_size: max_size.min(MAX_BLOB as u32),
                hints: Vec::new(),
                rounds: 0,
                next_try: Instant::now(),
            });
            // An explicit request restarts the retry budget.
            w.rounds = 0;
            w.next_try = Instant::now();
            for h in hints {
                if !w.hints.contains(&h) && h != self.me {
                    w.hints.push(h);
                }
            }
        }
        let _ = self.fetcher.queue.send(hash);
    }

    /// A new peer may hold blobs we failed to get: retry those it is hinted
    /// for (or all, if it is a pub).
    pub(crate) fn blob_peer_connected(&self, peer: PublicKey) {
        let mut any = false;
        {
            let mut wants = lock(&self.fetcher.wants);
            for w in wants.values_mut() {
                if w.rounds > 0 && w.hints.contains(&peer) {
                    w.next_try = Instant::now();
                    any = true;
                }
            }
        }
        if any {
            self.retry_wanted_blobs(false);
        }
    }

    /// Re-queue wanted blobs whose retry time has come (on new peers and
    /// periodically).
    pub(crate) fn retry_wanted_blobs(&self, force: bool) {
        let now = Instant::now();
        let due: Vec<[u8; 32]> = lock(&self.fetcher.wants)
            .iter()
            .filter(|(_, w)| force || w.next_try <= now)
            .map(|(h, _)| *h)
            .collect();
        for h in due {
            let _ = self.fetcher.queue.send(h);
        }
    }

    pub(crate) async fn fetch_loop(self: Arc<Self>, mut rx: mpsc::UnboundedReceiver<[u8; 32]>) {
        let sem = Arc::new(Semaphore::new(FETCH_PARALLEL));
        let mut retry = tokio::time::interval(RETRY_TICK);
        retry.tick().await;
        loop {
            let hash = tokio::select! {
                _ = self.cancel.cancelled() => return,
                _ = retry.tick() => {
                    self.retry_wanted_blobs(false);
                    continue;
                }
                h = rx.recv() => match h {
                    Some(h) => h,
                    None => return,
                },
            };
            if !lock(&self.fetcher.wants).contains_key(&hash)
                || !lock(&self.fetcher.inflight).insert(hash)
            {
                continue;
            }
            let Ok(permit) = sem.clone().acquire_owned().await else {
                return;
            };
            let me = self.clone();
            tokio::spawn(async move {
                let _permit = permit;
                me.fetch_one(hash).await;
                lock(&me.fetcher.inflight).remove(&hash);
            });
        }
    }

    fn blob_candidates(&self, hints: &[PublicKey]) -> Vec<PublicKey> {
        let connected: Vec<PublicKey> = self.connected_peers();
        let mut out = Vec::new();
        for h in hints {
            if connected.contains(h) && !out.contains(h) {
                out.push(*h);
            }
        }
        // Peers that replicate a hinted author are likely to have fetched it.
        let mut others: Vec<(usize, PublicKey)> = self
            .peers()
            .into_iter()
            .filter(|p| !out.contains(&p.remote))
            .map(|p| {
                let w = p.wants();
                let score = hints.iter().filter(|h| w.contains_key(h)).count();
                (score, p.remote)
            })
            .collect();
        others.sort_by_key(|o| std::cmp::Reverse(o.0));
        // Peers replicating an author first, then the authors themselves
        // (dialed), then everyone else.
        let (mut likely, mut rest): (Vec<_>, Vec<_>) = others.into_iter().partition(|o| o.0 > 0);
        // At most 3 of them before dialing the author, so the author is
        // always within the per-round candidate budget.
        if likely.len() > 3 {
            rest.splice(0..0, likely.split_off(3));
        }
        out.extend(likely.into_iter().map(|(_, p)| p));
        for h in hints {
            if !out.contains(h) && *h != self.me {
                out.push(*h);
            }
        }
        out.extend(rest.into_iter().map(|(_, p)| p));
        out.truncate(MAX_CANDIDATES);
        out
    }

    async fn fetch_one(&self, hash: [u8; 32]) {
        let Some(want) = lock(&self.fetcher.wants).get(&hash).cloned() else {
            return;
        };
        if self.blobs().has(&hash) {
            lock(&self.fetcher.wants).remove(&hash);
            self.emit(NetEvent::BlobReady { hash });
            return;
        }
        let blocked = self.store().blocked_by_me().unwrap_or_default();
        for peer in self.blob_candidates(&want.hints) {
            if blocked.contains(&peer) {
                continue;
            }
            match self.fetch_from(peer, &hash, want.max_size).await {
                Ok(bytes) => {
                    let stored = self.blobs().put_cached(&hash, &bytes);
                    match stored {
                        Ok(true) => {
                            add(&self.blob_stats.fetched, 1);
                            add(&self.blob_stats.fetched_bytes, bytes.len() as u64);
                            lock(&self.fetcher.wants).remove(&hash);
                            self.emit(NetEvent::BlobReady { hash });
                            return;
                        }
                        Ok(false) => tracing::debug!(?peer, "blob failed verification"),
                        Err(e) => {
                            tracing::warn!("storing blob: {e}");
                            return;
                        }
                    }
                }
                Err(e) => tracing::debug!(?peer, "blob fetch: {e}"),
            }
        }
        add(&self.blob_stats.fetch_failed, 1);
        let mut wants = lock(&self.fetcher.wants);
        if let Some(w) = wants.get_mut(&hash) {
            w.rounds += 1;
            if w.rounds >= MAX_ROUNDS {
                wants.remove(&hash);
            } else {
                w.next_try = Instant::now() + RETRY_BASE * (1u32 << (w.rounds - 1).min(5));
            }
        }
    }

    async fn blob_conn(&self, peer: PublicKey) -> Result<Connection, String> {
        if let Some(c) = lock(&self.fetcher.conns).get(&peer)
            && c.close_reason().is_none()
        {
            return Ok(c.clone());
        }
        let id = iroh::PublicKey::from_bytes(peer.as_bytes()).map_err(|e| e.to_string())?;
        let conn = tokio::time::timeout(
            self.cfg.dial_timeout,
            self.endpoint.connect(EndpointAddr::new(id), ALPN),
        )
        .await
        .map_err(|_| "dial timeout".to_string())?
        .map_err(|e| e.to_string())?;
        lock(&self.fetcher.conns).insert(peer, conn.clone());
        Ok(conn)
    }

    async fn fetch_from(
        &self,
        peer: PublicKey,
        hash: &[u8; 32],
        max_size: u32,
    ) -> Result<Vec<u8>, String> {
        let conn = self.blob_conn(peer).await?;
        let res = tokio::time::timeout(REQUEST_TIMEOUT, async {
            let (mut send, mut recv) = conn.open_bi().await.map_err(|e| e.to_string())?;
            let req = BlobRequest::Get { hash: *hash }
                .encode()
                .map_err(|e| e.to_string())?;
            send.write_all(&req).await.map_err(|e| e.to_string())?;
            send.finish().map_err(|e| e.to_string())?;
            let hdr = read_header(&mut recv).await?;
            match BlobResponse::decode(&hdr).map_err(|e| e.to_string())? {
                BlobResponse::Found { size } => {
                    if size > max_size {
                        return Err(format!("blob larger than expected: {size} > {max_size}"));
                    }
                    let mut buf = vec![0u8; size as usize];
                    recv.read_exact(&mut buf).await.map_err(|e| e.to_string())?;
                    if !hop_proto::blob::verify(hash, &buf) {
                        return Err("hash mismatch".into());
                    }
                    Ok(buf)
                }
                BlobResponse::NotFound => Err("not found".into()),
                BlobResponse::Busy => Err("busy".into()),
            }
        })
        .await
        .map_err(|_| "request timeout".to_string())?;
        if res.is_err() && conn.close_reason().is_some() {
            lock(&self.fetcher.conns).remove(&peer);
        }
        res
    }
}
