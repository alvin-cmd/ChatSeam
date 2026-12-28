# Contributing to ChatSeam

Use synthetic conversations, disposable Codex profiles and local mock models for development. Keep credentials, actual conversation files, private screenshots and machine paths out of commits, test logs and reports.

1. Install Git, an x64 Windows Rust toolchain, Python 3.11+ and Codex CLI. Install the matching MinGW toolchain if using Windows GNU Rust.
2. Run `cargo build --locked` and `cargo test --locked --all-targets`. For UI changes install the dev dependencies with `npm ci`.
3. Exercise your change with [the integration checks](docs/verification.md). For session changes run the native probe and add assertions for both prior model context and the next completed turn.
4. Format with `cargo fmt --all` and lint with `cargo clippy --locked --all-targets -- -D warnings`. Update docs and screenshots when behavior changes.
5. Include the tested host and CLI versions, limitations, and a small reproduction in your pull request. Never enable a new storage version solely because an example transcript opens.

## Design constraints

Keep all user actions in Codex. Read host style variables, respect reduced motion and keyboard navigation, and test the narrow conversation panel. Treat incoming text as data. Build and validate data structures on both ends. Preserve local-only projects and chat versions. Avoid arbitrary remote commands and automatic deletion.

Keep releases and directory submissions manual. CI builds and tests the plugin without publishing a release or submitting it to the directory.
