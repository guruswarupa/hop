# Running a Hop pub on a Raspberry Pi

A pub is an always-on Hop node. It keeps copies of its members' feeds and
images and hands them to members' phones whenever they come online, so posts
arrive even while their author's phone is off. It cannot read private messages
or forge posts, and it does not join its members' networks together.

## What you need

- A Raspberry Pi 3, 4 or 5 (a Pi 2 works for small groups), powered on all the time.
- Raspberry Pi OS Lite, **64-bit recommended** (32-bit works too).
- An internet connection. **No port forwarding, domain or static IP is needed**:
  the pub reaches phones through iroh's public relays when a direct connection
  isn't possible.
- Optional, for faster direct connections: forward **UDP port 7777** on the
  router to the Pi.
- Storage: text is tiny (a few KB per post); images take most of the space.
  A 32 GB card is plenty for a group of friends.

## Install

1. Find the Pi's OS type:
   ```sh
   uname -m      # aarch64 → linux-arm64, armv7l → linux-armv7
   ```
2. Download the matching `hop-pub-<version>-linux-arm64.tar.gz` (or `-linux-armv7`)
   from the latest GitHub release onto the Pi, then:
   ```sh
   tar xzf hop-pub-*-linux-arm64.tar.gz
   cd hop-pub-*-linux-arm64
   sudo ./install-pub.sh "Our pub"
   ```
3. The installer sets up a `hop-pub` system service that starts on boot and
   restarts if it stops, then prints the pub's invite code (`hop1....`).
4. On each phone: **Hop → Settings → Pubs → Add**, and paste the code.

## Everyday use

| Task | Command |
|---|---|
| Status | `systemctl status hop-pub` |
| Logs | `journalctl -u hop-pub -f` |
| Invite code again | `journalctl -u hop-pub -o cat \| grep -o 'hop1\.[a-z0-9]*' \| tail -1` |
| Restart | `sudo systemctl restart hop-pub` |
| Stop | `sudo systemctl stop hop-pub` |
| Change name | edit `/etc/hop-pub.env`, then restart |

**Update**: download the new release, unpack it, and run `sudo ./install-pub.sh`
again. The identity and data are kept.

**Back up** `/var/lib/hop-pub/identity.key`. It is the pub's identity: if it is
lost, members have to add a new invite code.

## How the pieces fit

```
phone A ──┐                          ┌── phone B
          ├── iroh relay (public) ───┤
          └────── your Pi pub ───────┘
```

- **iroh relays** (run by the iroh project) only help phones find and reach each
  other through home routers and mobile networks. They pass encrypted bytes and
  store nothing.
- **Your Pi pub** is a Hop node that stores and serves feeds and images. It is
  reached the same way as a phone, by its key, through direct connections or
  the relays.

## Advanced: your own iroh relay

To remove the dependency on the public relays entirely, a Pi can also run
`iroh-relay`. That needs a domain name pointing at your home IP, TCP ports 80
and 443 and UDP port 3478 forwarded to the Pi, and a TLS certificate (the relay
can get one from Let's Encrypt). The Hop app does not yet let you choose a
relay; this is planned.
