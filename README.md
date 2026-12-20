# Nest

A Slint application

A [Slint](https://slint.dev) app for desktop (macOS, Linux, Windows), Android, iOS, written in Rust.

```sh
./dev doctor     # what can this machine build?
./dev run        # open the app
./dev check      # fmt + clippy + tests (what CI runs)
./dev package    # installer for this OS, in dist/
```

Releases are automatic: merge a `feat:` or `fix:` commit to `main`. See [docs/releasing.md](docs/releasing.md).
Working with an AI agent or a new teammate? Start with [AGENTS.md](AGENTS.md).

## Layout
- `crates/nest-core`: pure logic, no UI
- `crates/nest-ui`: Slint UI, desktop binary, platform entry points
- `android/`: native shell
- `ios/`: native shell
- `app.env`: app identity read by every script

## Licensing
Free software under [GPL-3.0-or-later](LICENSE). See [CONTRIBUTING.md](CONTRIBUTING.md) to help.
