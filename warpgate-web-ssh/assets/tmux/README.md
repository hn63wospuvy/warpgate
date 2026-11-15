# Bundled tmux

Static tmux builds that web SSH can install into `~/.local/share/warpgate/tmux` on a
target that has no tmux (with the user's consent), so background shells survive
Warpgate restarts.

- Source: https://github.com/mjakob-gh/build-static-tmux/releases/tag/v3.6b
  (`tmux.linux-amd64.stripped.gz`, `tmux.linux-arm64.stripped.gz`)
- tmux is ISC-licensed; the builds statically link musl, ncurses and libevent.
- `SHA256SUMS` matches the digests GitHub publishes for these release assets.

To update: download the new release assets, check their digests against the release
page, replace the files and `SHA256SUMS`.
