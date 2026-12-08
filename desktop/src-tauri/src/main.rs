// Never show a console window on Windows (debug builds included): Hop is a window app.
#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod api;
mod audio;
mod b64;
mod pubs;

use std::path::PathBuf;
use std::sync::{Arc, Mutex, Weak};

use hop_core::{HopEvent, HopListener, HopNode, NodeConfig, NodeOptions};
use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, Manager, State};

/// Written when a sign-out could not finish at once (something still held a file); the next start finishes it.
const RESET_MARKER: &str = "reset-on-next-start";

/// The files Hop keeps in its data folder. Sign-out removes these and nothing else, so a mistaken
/// HOP_DESKTOP_DATA can never wipe an unrelated folder.
const HOP_FILES: [&str; 10] = [
    "hop.db",
    "hop.db-shm",
    "hop.db-wal",
    "hop.db-journal",
    "pubs.json",
    "pubs.json.checked",
    "pubs.json.etag",
    "pubs-config.json",
    "identity.key.tmp",
    "identity.key", // the account key goes last
];

/// One pass over Hop's own files. True once none are left.
fn wipe_pass(dir: &std::path::Path) -> bool {
    let _ = std::fs::remove_dir_all(dir.join("blobs"));
    let mut left = dir.join("blobs").exists();
    for f in HOP_FILES {
        let p = dir.join(f);
        if p.exists() {
            let _ = std::fs::remove_file(&p);
            left |= p.exists();
        }
    }
    !left
}

/// Removes this account from the computer, retrying for up to `patience` while Windows lets go of files that
/// were just closed. The account key is removed last, so a half-finished wipe still opens as the same
/// account rather than as a new one sitting on someone else's data.
fn wipe_hop_dir(dir: &std::path::Path, patience: std::time::Duration) -> bool {
    let start = std::time::Instant::now();
    loop {
        if wipe_pass(dir) {
            return true;
        }
        if start.elapsed() >= patience {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
}

/// Finishes a sign-out that had to wait for a restart.
fn apply_pending_sign_out(dir: &std::path::Path) {
    let marker = dir.join(RESET_MARKER);
    if marker.exists() {
        wipe_hop_dir(dir, std::time::Duration::from_secs(10));
        let _ = std::fs::remove_file(&marker);
    }
}

struct App {
    dir: PathBuf,
    node: Mutex<Option<Arc<HopNode>>>,
    audio: Arc<audio::CallAudio>,
}

/// Forwards the core's events to the web view, and starts or stops the call audio as calls go
/// live or end.
struct Events {
    app: AppHandle,
    audio: Arc<audio::CallAudio>,
    node: Weak<HopNode>,
}

impl HopListener for Events {
    fn on_event(&self, event: HopEvent) {
        if let HopEvent::CallState { call_id, state, .. } = &event {
            use hop_core::CallState::*;
            match state {
                Active => {
                    if let Some(n) = self.node.upgrade() {
                        let app = self.app.clone();
                        let report: Arc<dyn Fn(String) + Send + Sync> = Arc::new(move |msg| {
                            let _ = app.emit("hop-audio-error", msg);
                        });
                        self.audio.start(n, call_id.clone(), report);
                    }
                }
                Ended { .. } => self.audio.stop(),
                _ => {}
            }
        }
        let _ = self.app.emit("hop-event", &event);
    }
}

fn open_node(app: &AppHandle, st: &App, words: Option<String>) -> Result<(), String> {
    if st.node.lock().unwrap().is_some() {
        return Ok(());
    }
    let dir = st.dir.to_string_lossy().to_string();
    let defaults = hop_core::default_pubs_cached(&st.dir);
    let pubs = pubs::PubsConfig::load(&st.dir).startup_invites(&defaults);
    let config = NodeConfig {
        pubs,
        relay_mode: false,
    };
    let node = match words {
        Some(w) => HopNode::restore_with(&dir, w.trim(), config, NodeOptions::default()),
        None => HopNode::open_with(&dir, config, NodeOptions::default()),
    }
    .map_err(|e| match e {
        hop_core::HopError::Invalid { msg } => msg,
        other => other.to_string(),
    })?;
    node.set_media_sink(Some(st.audio.sink()));
    node.set_listener(Box::new(Events {
        app: app.clone(),
        audio: st.audio.clone(),
        node: Arc::downgrade(&node),
    }));
    node.start().map_err(|e| e.to_string())?;
    *st.node.lock().unwrap() = Some(node);
    Ok(())
}

#[tauri::command]
fn app_status(app: AppHandle, st: State<'_, App>) -> Value {
    json!({
        "has_identity": HopNode::has_identity_at(&st.dir),
        "running": st.node.lock().unwrap().is_some(),
        // From tauri.conf.json, which the release build sets from the tag.
        "version": app.package_info().version.to_string(),
    })
}

/// Opens the identity on this computer (creating a new one on first run) and starts the node.
#[tauri::command]
async fn start_app(app: AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let st = app.state::<App>();
        open_node(&app, &st, None)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Restores an account from its 24 recovery words.
#[tauri::command]
async fn restore_identity(app: AppHandle, words: String) -> Result<(), String> {
    let app2 = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let st = app2.state::<App>();
        open_node(&app2, &st, Some(words))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Signs out of this computer: stops the node and any call audio, removes the account, feeds and messages from
/// this computer, and returns so the window can go back to the welcome screen. Nothing is deleted from the phone
/// or from other people; the account can be restored with its 24 words. If a file is still held after a few
/// seconds, the rest is finished on a restart.
#[tauri::command]
async fn sign_out(app: AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let st = app.state::<App>();
        st.audio.stop();
        let node = st.node.lock().unwrap().take();
        if let Some(n) = node {
            n.stop();
            drop(n);
        }
        if wipe_hop_dir(&st.dir, std::time::Duration::from_secs(8)) {
            return Ok(());
        }
        std::fs::write(st.dir.join(RESET_MARKER), b"").map_err(|e| e.to_string())?;
        app.restart()
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn api(app: AppHandle, method: String, args: Value) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let st = app.state::<App>();
        let node = st.node.lock().unwrap().clone().ok_or("Hop isn't running")?;
        api::call(&node, &st.audio, &st.dir, &method, &args)
    })
    .await
    .map_err(|e| e.to_string())?
}

fn main() {
    tauri::Builder::default()
        .setup(|app| {
            // HOP_DESKTOP_DATA moves everything (account, feeds, images) somewhere else: for
            // trying a second account on the same computer, or for tests that must not touch real data.
            let dir = match std::env::var_os("HOP_DESKTOP_DATA") {
                Some(d) => PathBuf::from(d),
                None => app.path().app_data_dir()?,
            };
            std::fs::create_dir_all(&dir)?;
            apply_pending_sign_out(&dir);
            app.manage(App {
                dir,
                node: Mutex::new(None),
                audio: Arc::new(audio::CallAudio::default()),
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            app_status,
            start_app,
            restore_identity,
            sign_out,
            api
        ])
        .run(tauri::generate_context!())
        .expect("error while running Hop");
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("hop-signout-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn fill(d: &std::path::Path) {
        std::fs::write(d.join("identity.key"), [7u8; 32]).unwrap();
        std::fs::write(d.join("hop.db"), b"x").unwrap();
        std::fs::write(d.join("hop.db-wal"), b"x").unwrap();
        std::fs::write(d.join("pubs.json"), b"{}").unwrap();
        std::fs::create_dir_all(d.join("blobs")).unwrap();
        std::fs::write(d.join("blobs").join("a"), b"y").unwrap();
    }

    #[test]
    fn signing_out_removes_hop_files_and_only_hop_files() {
        let d = temp("hop");
        fill(&d);
        std::fs::write(d.join("holiday-photos.zip"), b"keep me").unwrap();
        assert!(wipe_hop_dir(&d, Duration::from_secs(1)));
        assert!(
            !d.join("identity.key").exists()
                && !d.join("hop.db").exists()
                && !d.join("blobs").exists()
        );
        assert!(
            d.join("holiday-photos.zip").exists(),
            "unrelated files stay"
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_pending_sign_out_finishes_on_the_next_start_and_clears_its_marker() {
        let d = temp("pending");
        fill(&d);
        std::fs::write(d.join(RESET_MARKER), b"").unwrap();
        apply_pending_sign_out(&d);
        assert!(!d.join("identity.key").exists() && !d.join(RESET_MARKER).exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn without_the_marker_nothing_is_touched() {
        let d = temp("nomarker");
        fill(&d);
        apply_pending_sign_out(&d);
        assert!(d.join("identity.key").exists() && d.join("hop.db").exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn wiping_an_empty_or_foreign_folder_does_nothing_and_succeeds() {
        let d = temp("foreign");
        std::fs::write(d.join("notes.txt"), b"mine").unwrap();
        assert!(wipe_hop_dir(&d, Duration::from_secs(1)));
        assert!(d.join("notes.txt").exists());
        let _ = std::fs::remove_dir_all(&d);
    }
}
