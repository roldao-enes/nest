# Nest

A local-first household PWA hosted by a Raspberry Pi-friendly HTTP hub.

```sh
./dev doctor     # what can this machine build?
./dev hub        # run the local HTTP hub
./dev check      # fmt + clippy + tests (what CI runs)
```

The supported deployment target is Raspberry Pi OS 64-bit (Bookworm/Debian 12)
on `aarch64`, with the PWA and JSON API served from one origin behind HTTPS.
See [docs/pi-pwa.md](docs/pi-pwa.md) for deployment details.

Releases are automatic: merge a `feat:` or `fix:` commit to `main`. See [docs/releasing.md](docs/releasing.md).
Working with an AI agent or a new teammate? Start with [AGENTS.md](AGENTS.md).

## Layout
- `crates/nest-core`: pure household logic and persistence
- `crates/nest-hub`: HTTP server, JSON sync API, and Pi runtime
- `web/`: PWA shell, service worker, and browser persistence
- `app.env`: project identity read by scripts

## Licensing
Free software under [GPL-3.0-or-later](LICENSE). See [CONTRIBUTING.md](CONTRIBUTING.md) to help.
