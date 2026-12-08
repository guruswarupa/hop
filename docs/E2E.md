# End-to-end testing

This page covers what the end-to-end suite runs, how to run it, and the latest results. Every run uses the **signed release APK** (R8-minified, real Rust core, no demo mode) on two emulators. They talk to each other the way two real phones would: through iroh's public relays and discovery. The suite never adds a LAN shortcut or an `adb forward`.

## Setup

| | |
|---|---|
| Phones | AVDs `hop1` (`emulator-5554`) and `hop2` (`emulator-5556`), Android 15, arm64 images (the same `.so` that real phones load), run headless |
| APK | `android/app/build/outputs/apk/release/app-release.apk`, versionName 0.1.0 (1), arm64-v8a + x86_64 |
| Driver | `scripts/e2e/two_phones.py` (scenario) and `scripts/e2e/hopui.py` (adb, uiautomator and screenshot helpers). The UI is driven by Compose test tags, exposed as resource ids. |
| Mock peers | `target/debug/hop run --control` (CLI nodes C and D, driven over stdin) and `target/debug/hop-pub` |

```sh
source ~/hop-setup/env.sh
scripts/build-release.sh                      # builds the core and the APK, verifies the signature, prints path + SHA-256
emulator -avd hop1 -port 5554 -no-window -no-audio -no-snapshot &
emulator -avd hop2 -port 5556 -no-window -no-audio -no-snapshot &
cargo build -p hop-cli -p hop-pub
python3 -u scripts/e2e/two_phones.py --peers --shots brand/screenshots/e2e
```

Every step prints `PASS`/`FAIL` with its timing. When a step fails, the script saves `fail-A.png`/`fail-B.png` and both logcats to `$HOP_E2E_SHOTS` (default `/tmp/hop-e2e/shots`). Every CLI and pub process it starts is killed on exit.

## Results: release APK, 2026-12-08 (final run, all green)

| # | Step | Result | Step time | Propagation |
|---|---|---|---|---|
| 1 | Install the release APK on both emulators | PASS | 2.1 s | |
| 2 | A onboards and creates an invite (277-char `hop1.` code) | PASS | 23.5 s | |
| 3 | B onboards **with airplane mode on**, pastes the code, sees the offline banner, then goes online | PASS | 48.4 s | |
| 4 | Both see each other in Following/Followers | PASS | 31.4 s | |
| 5 | A posts; B's Home shows it live | PASS | 20.4 s | arrived in 2.1 s |
| 6 | B likes and replies | PASS | 17.0 s | |
| 7 | A gets the like and reply notifications and sees the reply in the thread | PASS | 18.4 s | 18.4 s |
| 8 | DMs both ways | PASS | 43.7 s | A→B 7.1 s, B→A 3.1 s |
| 9 | Profile post/follower/following counts are right on both sides | PASS | 34.2 s | |
| 10 | B edits their display name; A sees the new name | PASS | 22.2 s | 7.0 s |
| 11 | Force-stop A, B posts meanwhile, relaunch A: data persists and sync resumes | PASS | 24.8 s | resynced 9.0 s after relaunch |
| 12 | Airplane mode on B: offline banner, post queued, delivered on recovery | PASS | 26.8 s | 8.2 s after reconnect |
| 13 | CLI peers: C (followed by B) shows on A's Network tab; D (3 hops from A) never does | PASS | 78.0 s | C on A after 9.9 s; D absent on A, present on B |
| 14 | Pub: C posts while B is stopped and A is offline, then C quits; A gets the post from `hop-pub` | PASS | 84.8 s | 27.5 s after A came back |
| 15 | A blocks C: C's posts disappear and new ones stop arriving | PASS | 72.4 s | |
| | **Total** | **15/15** | **548 s** | |

Earlier full runs of steps 1–12 passed with similar numbers: live post 2.1–2.6 s, DMs 2–7 s, rename 6.5–9 s, restart resync 7.7–20.6 s, airplane recovery 8–17 s. The variance is mostly how long the relay takes to re-establish after a restart or a network change.

Screenshots from the final run: `brand/screenshots/e2e/01-…16-*.png`.

## Other suites (same day)

| Suite | Result |
|---|---|
| `cargo test --workspace` | all pass (2 min 22 s) |
| `cargo clippy --workspace --all-targets -- -D warnings` | clean |
| Android unit tests (`testDebugUnitTest`) | 43/43 |
| Instrumented (`connectedDebugAndroidTest`) on hop1 and hop2 | 4/4 on each. `HopFlowTest` (2, UI on `FakeBackend`); `RustBackendNetworkTest` (2, two real Rust nodes in one process: invite, follow, post, like, reply, DMs, profile edit, paging; restart persistence) |

## Bugs the e2e found and fixed

| Bug | Fix | Regression test |
|---|---|---|
| Release build crashed right after onboarding: `NoSuchMethodException: WorkDatabase_Impl.<init>` (R8 stripped Room/WorkManager constructors) | Keep rules in `proguard-rules.pro` for Room, WorkManager, JNA and `uniffi.hop.**` | e2e step 2+ on the minified APK |
| iroh on Android could not read system DNS (`ndk_context not initialized`), so relay and discovery lookups failed | JNI `HopAndroid.installContext` → `install_android_jni_context`, called before the node opens | e2e (all networked steps); logcat shows `android context installed` |
| `create_invite` panicked with "there is no reactor running" while waiting for a relay address | Sleep is now created inside the runtime (`my_addr_settled`) | `hop-core/tests/api.rs::create_invite_while_relay_is_unreachable_does_not_panic` |
| A truncated or damaged invite showed `encoding error: bad base32…` | Human errors: "this invite code is incomplete or damaged…" and "that isn't a Hop invite…" | `hop-proto` `truncated_code_gets_a_human_error`; `InviteCodesTest` |
| The offline banner never appeared (the node still reported a relay URL and peers after the network was gone) | The banner reads the OS network state (`ConnectivityManager`) | e2e steps 3 and 12 |
| Paging cursor skipped or duplicated reposts and likes (cursor was `ts`, but lists sort by repost or like time) | `PostView.sort_ts` / `repost_ts`; the app pages on `sortTs` | `timeline_paging_with_sort_ts_visits_every_post_once`, `likes_by_pages_by_like_time` |

Harness-only issues (not app bugs):
- `adb input text` drops characters in long strings. The driver now types in chunks, reads the field back and retries.
- A stale `hop-pub` from an aborted run held UDP 7788. The driver now kills every child process on exit and shows the pub's error.

## Not covered by the emulators

The two emulators share one Mac and one uplink, so this suite proves the relay path works but not NAT traversal between different carriers. See the risk list in the hand-off notes. In short:
- relay availability
- hole-punching on CGNAT and mobile networks
- Doze and OEM battery killers on real devices
- the share text carries the plain code rather than a link, because chat apps won't linkify `hop://`; the app finds the code on the clipboard or in shared text
- clock skew between phones
