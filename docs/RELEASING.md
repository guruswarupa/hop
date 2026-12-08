# Releasing

Pushing a version tag builds everything and publishes it to a GitHub release.

```sh
# 1. Bump the version (three places must agree; the workflow checks them):
#      Cargo.toml                       version = "0.2.2"
#      android/app/build.gradle.kts     versionName default "0.2.2", and raise versionCode
#      (Cargo.lock updates itself on the next build)
# 2. Merge that to main, then tag and push:
git tag v0.2.2
git push origin v0.2.2
```

The **Release** workflow (`.github/workflows/release.yml`) then:

| Job | Runs on | Produces |
|---|---|---|
| Check version | Linux | fails early if the tag, `Cargo.toml` and `build.gradle.kts` disagree |
| Android APK | Linux | `hop-<version>.apk`, built by `scripts/build-release.sh` (real core for arm64 + x86_64, R8, signed) |
| Pub (Linux, Windows) | Linux | `hop-pub-<version>-linux-{x86_64,arm64,armv7}.tar.gz`, `…-windows-x86_64.zip` |
| Pub (macOS) | macOS | `hop-pub-<version>-macos-{arm64,x86_64}.tar.gz` |
| Publish | Linux | `SHA256SUMS` (via `scripts/make-sums.sh`), then creates the release if it does not exist, or adds the files to it if you made it already |

A tag with a dash (`v0.3.0-rc1`) is published as a pre-release. Release notes are generated from the
merged pull requests; edit them on GitHub afterwards if you want to say more.

## Signing secrets (one-time)

Phones only accept an update signed with the same key as the installed app, so the release must
use the project's real key. The workflow reads it from four repository secrets
(Settings → Secrets and variables → Actions):

| Secret | Value |
|---|---|
| `ANDROID_KEYSTORE_BASE64` | the keystore file, base64-encoded: `base64 -w0 release.keystore` (macOS: `base64 -i release.keystore`) |
| `ANDROID_KEYSTORE_PASSWORD` | `storePassword` from your `keystore.properties` |
| `ANDROID_KEY_ALIAS` | `keyAlias` |
| `ANDROID_KEY_PASSWORD` | `keyPassword` |

These are the same values `scripts/build-release.sh` reads from the `keystore.properties` file on the
maintainer's machine. **Without them the workflow builds an unsigned APK and refuses to publish**
(the builds are kept as workflow artifacts), rather than ship an app nobody can update to.

## Trying it without making a release

Actions → Release → *Run workflow*, enter the tag (for example `v0.2.1`) and leave **Publish** off.
Everything is built and kept as workflow artifacts (`release-files`); nothing is published. Turn
**Publish** on to publish from a manual run (the tag must already exist).

## Building by hand

The workflow only calls the scripts you can run yourself: `scripts/build-release.sh` for the APK,
`scripts/build-pub-all.sh VERSION OUTDIR` for the pub, and `scripts/make-sums.sh DIR` for the checksums.
