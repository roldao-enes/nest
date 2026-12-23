# Releasing Nest

Nest releases contain the PWA hub and static browser assets for Raspberry Pi
OS 64-bit (Bookworm/Debian 12) on `aarch64`. Native and desktop artifacts are
not produced.

## Normal flow

1. Work on a feature branch and use Conventional Commits.
2. Run `./dev check` and `scripts/check-pwa.sh`.
3. Merge a `feat:` or `fix:` commit to `main`.
4. Release automation calculates the next version, tags it, builds the
   `nest-hub` aarch64 artifact, and packages `web/` plus the Pi service.

Version rules remain:

| Commit | Version |
|---|---|
| `type!:` or `BREAKING CHANGE:` | MAJOR |
| `feat:` | MINOR |
| `fix:` | PATCH |
| docs/chore/ci/test/refactor | no release |

Preview with:

```sh
./dev version
```

## Deployment validation

Before calling a release Pi-ready:

- run the Rust workspace and PWA checks;
- build for `aarch64-unknown-linux-gnu`;
- install the staged hub and `web/` tree on Raspberry Pi OS Bookworm;
- verify loopback health and same-origin HTTPS access through the reverse
  proxy;
- exercise offline reload, failed sync, reconnect, and backup/restore.

Physical Pi and browser validation results belong in
[`browser-compatibility.md`](browser-compatibility.md).
