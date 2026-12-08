# Hop for desktop (Windows, macOS, Linux)

A desktop app that is the same Hop: your account is a key on the computer, posts travel friend to
friend, there is no server. It uses the same Rust core as the phone app, so it follows people, talks to
the same pubs and keeps the same feeds.

It is a [Tauri](https://tauri.app) app, not Electron: the interface is web pages shown in the web view
the system already has (WebView2 on Windows, WebKit on macOS, WebKitGTK on Linux), and the app around
them is Rust.

```
desktop/
  src-tauri/   the app: Tauri (Rust). Opens a HopNode, forwards its events to the window, and runs call
               audio (microphone and speakers) through cpal (WASAPI, CoreAudio, ALSA).
  ui/          the interface: plain HTML, CSS and JavaScript modules, no build step.
  tests/       tests for the interface logic (`node --test desktop/tests/*.test.mjs`).
```

## What it does

Account (create, or restore from the 24 recovery words), home feed (Following and Network), posting
with up to 4 images, replies, quotes, likes, reposts, @-tag suggestions, threads, profiles with
photos, follows and followers, discovery and search, grouped notifications, direct messages, group
chats, invite codes, settings (profile, backup words, pubs, storage, a sound check) and **voice calls**
with the phone app and other Hop computers.

Not in this version: video calls, group calls, push notifications while the app is closed, and echo
cancellation (use headphones on a call, or the other person hears themselves).

## Install

Download the file for your system from the release:

| System | File | Notes |
|---|---|---|
| Windows 10/11 | `hop-<version>-windows-x64-setup.exe` | SmartScreen may say "Windows protected your PC": choose **More info**, then **Run anyway**. |
| macOS 11+ (Apple silicon and Intel) | `hop-<version>-macos-universal.dmg` | Open it and drag Hop to Applications. The app is not notarized, so the first time use right-click, **Open**, then **Open** again (or run `xattr -dr com.apple.quarantine /Applications/Hop.app`). macOS asks for the microphone the first time you take a call. |
| Linux (x86-64) | `hop-<version>-linux-x64.AppImage` or `.deb` | AppImage: `chmod +x` it and run it. Debian and Ubuntu: `sudo apt install ./hop-<version>-linux-x64.deb`. Needs WebKitGTK 4.1 (Ubuntu 22.04 or newer). |

None of the installers is code-signed or notarized yet: that needs a Windows certificate and an Apple
developer account, which the project does not have.

## Your data

| System | Folder |
|---|---|
| Windows | `%APPDATA%\social.hop.desktop` |
| macOS | `~/Library/Application Support/social.hop.desktop` |
| Linux | `~/.local/share/social.hop.desktop` |

The account is `identity.key` in there. To move an account to another device, use the 24 recovery words
(Settings, Back up your account) and choose "I already have an account" on the other device.

**One device at a time.** An account's key is also its network address, so two devices online with the
same account fight over that address: each connects and knocks the other off, again and again (on a
phone you see the peer count bounce, for example 4, 5, 4, 5), and your friends reach whichever device
happens to hold the connection. Each device also keeps its own chain of posts, and two writers fork it.
Either close Hop on one of the devices while you use the other, or (better) give the computer its own
account and connect the two with an invite. To leave an account on a computer, use Settings, This
computer, **Sign out**: it removes the account, feeds and messages from this computer; nothing is deleted
from the phone or from other people, and the account can be restored with its 24 words.

## Build and run

You need Rust and the Tauri CLI. Then, per system:

- **Windows**: the MSVC toolchain; WebView2 (already on Windows 11 and recent Windows 10).
- **macOS**: Xcode command line tools (`xcode-select --install`).
- **Linux**: `sudo apt install libwebkit2gtk-4.1-dev libgtk-3-dev libayatana-appindicator3-dev librsvg2-dev
  libasound2-dev libssl-dev pkg-config patchelf` (or your distribution's equivalents).

```sh
cargo install tauri-cli --version "^2" --locked   # once
cd desktop/src-tauri
cargo tauri dev        # run it
cargo tauri build      # installers in target/release/bundle/
```

`cargo build` also works for a quick check: the web files in `desktop/ui` are embedded in the
executable. Set `HOP_DESKTOP_DATA` to a folder to keep a build's account and data apart from the
installed app, for example to try a second account on the same computer.

## How the window talks to the core

The window calls one command, `api(method, args)`, and the Rust side maps `method` onto a `HopNode`
call (`desktop/src-tauri/src/api.rs`). Results are the core's own records as JSON (`hop-core`'s
optional `serde` feature; image bytes are base64). Core events (new posts, messages, calls) arrive in
the window as the `hop-event` event.

## Releases

`.github/workflows/desktop.yml` tests the app and builds its installers on Windows, macOS and Linux for
every pull request that touches the desktop app or the core. Like `pub-build.yml`, it never touches a
GitHub release itself: it can also be called by `main.yml` with the release version, and each system keeps
its installers and checksums as the artifact `hop-desktop-<version>-<windows|macos|linux>`. To ship them
with a release, `main.yml` needs a job that calls it, and the release job needs to copy their files next
to the others:

```yaml
  desktop:
    name: Desktop
    needs: plan
    uses: ./.github/workflows/desktop.yml
    with:
      version: ${{ needs.plan.outputs.version }}
```

```yaml
      - uses: actions/download-artifact@v4
        with:
          pattern: hop-desktop-${{ needs.plan.outputs.version }}-*
          merge-multiple: true
          path: dist
```

(The release job lists `needs: [plan, rust, android, scripts, pubs, desktop]`.)
