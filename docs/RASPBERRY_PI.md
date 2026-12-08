# Running a Hop pub on a Raspberry Pi

A Raspberry Pi makes a good pub: cheap, quiet and always on. Install it like
any Linux machine. On the Pi (Raspberry Pi OS Lite, 64-bit recommended):

```sh
curl -fsSL https://raw.githubusercontent.com/nareshkarthigeyan/hop/main/scripts/install-pub.sh | sh
```

The installer picks the right build (`linux-arm64` or `linux-armv7`), sets up
the `hop-pub` service and prints the pub's invite code. Pi 2, 3, 4, 5 and
Zero 2 work; the Pi Zero/1 (ARMv6) doesn't. No port forwarding is needed;
forwarding UDP 7777 on the router to the Pi is optional.

Everything else (status, logs, updating, settings, a private pub, backing up
`identity.key`) is in **[RUN_A_PUB.md](RUN_A_PUB.md)**.

## Advanced: your own iroh relay

To remove the dependency on the public relays entirely, a Pi can also run
`iroh-relay`. That needs a domain name pointing at your home IP, TCP ports 80
and 443 and UDP port 3478 forwarded to the Pi, and a TLS certificate (the relay
can get one from Let's Encrypt). Start the pub with `--relay <url>`; the Hop
app does not yet let you choose a relay.
