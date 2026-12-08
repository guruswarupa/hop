# Hop for Windows

A desktop app for Windows 10/11 that is the same Hop: your account is a key on the PC, posts travel
friend to friend, there is no server. It uses the same Rust core as the phone app, so it follows
people, talks to the same pubs and keeps the same feeds.

```
desktop/
  src-tauri/   the Windows app: Tauri (Rust). Opens a HopNode, forwards its events to the window,
               and runs call audio (microphone and speakers) through cpal/WASAPI.
  ui/          the interface: plain HTML, CSS and JavaScript modules, no build step.
  tests/       tests for the interface logic (`node --test desktop/tests/avatar.test.mjs`).
```

## What it does

Account (create, or restore from the 24 recovery words), home feed (Following and Network), posting
with up to 4 images, replies, quotes, likes, reposts, @-tag suggestions, threads, profiles with
photos, follows and followers, discovery and search, grouped notifications, direct messages, group
chats, invite codes, settings (profile, backup words, pubs, storage), and **voice calls** with the
phone app and other Hop PCs.

Not in this version: video calls, group calls, push notifications while the app is closed, and echo
cancellation (use headphones on a call, or the other person hears themselves).

## Your data

Everything lives in `%APPDATA%\social.hop.desktop`. The account is `identity.key` in there. To move
an account to another device, use the 24 recovery words (Settings, Back up your account) and choose
"I already have an account" on the other device.

**One device at a time.** An account's key is also its network address, so two devices online with the
same account fight over that address: each connects and knocks the other off, again and again (on a
phone you see the peer count bounce, for example 4, 5, 4, 5), and your friends reach whichever device
happens to hold the connection. Each device also keeps its own chain of posts, and two writers fork it.
Either close Hop on one of the devices while you use the other, or (better) give the PC its own account
and connect the two with an invite. To leave an account on the PC, use Settings, This PC, **Sign out of
this PC**: it removes the account, feeds and messages from this PC and restarts Hop; nothing is deleted
from the phone or from other people, and the account can be restored with its 24 words.

## Build and run

You need Rust (the MSVC toolchain), the Tauri CLI, and WebView2 (already on Windows 11 and recent
Windows 10).

```sh
cargo install tauri-cli --version "^2" --locked   # once
cd desktop/src-tauri
cargo tauri dev        # run it
cargo tauri build      # installer in target/release/bundle/nsis/
```

`cargo build` also works for a quick check: the web files in `desktop/ui` are embedded in the
executable.

## How the window talks to the core

The window calls one command, `api(method, args)`, and the Rust side maps `method` onto a `HopNode`
call (`desktop/src-tauri/src/api.rs`). Results are the core's own records as JSON (`hop-core`'s
optional `serde` feature; image bytes are base64). Core events (new posts, messages, calls) arrive in
the window as the `hop-event` event.

## Releases

`.github/workflows/desktop.yml` builds and tests the app on every pull request that touches it, and on
a version tag attaches `hop-<version>-windows-x64-setup.exe` (with its checksum) to the GitHub
release. The installer is not code-signed, so Windows SmartScreen asks for confirmation the first
time ("More info", then "Run anyway").
