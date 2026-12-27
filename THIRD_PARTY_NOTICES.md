# Third-party notices

ChatSeam's original code, vector artwork and documentation use the [MIT license](LICENSE). The license does not grant rights to the Codex or OpenAI brands. ChatSeam is an independent project. It is not affiliated with OpenAI.

The [bundled notice file](plugin/NOTICE.txt) identifies the Rust packages pinned by [Cargo.lock](Cargo.lock), their versions, repositories, license expressions and distributed license texts for the Windows x64 build. It includes build dependencies to keep source-built and packaged notices together. Run `python scripts/package.py` after dependency changes to regenerate the inventory.

The transport uses [snow](https://crates.io/crates/snow), [x25519-dalek](https://crates.io/crates/x25519-dalek), [mdns-sd](https://crates.io/crates/mdns-sd), [rand](https://crates.io/crates/rand) and [zeroize](https://crates.io/crates/zeroize). Other dependencies include [serde](https://serde.rs), [notify](https://crates.io/crates/notify), [ignore](https://crates.io/crates/ignore), [sha2](https://crates.io/crates/sha2) and [windows-sys](https://crates.io/crates/windows-sys).

Codex CLI, Git, Rust, Python, Chromium and Playwright are external tools and are not bundled. The [Codex source](https://github.com/openai/codex) and [BTWN](https://github.com/iaMO3/BTWN) informed the design investigation. Their application code and artwork are not included.

