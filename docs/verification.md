# Verification

The local Windows x64 test environment used Codex CLI `0.180.0-alpha.5.1`, Rust `1.101.0` with MinGW, Python 3.14 and Edge through Playwright. The two computers in the integration checks are separate processes, data directories, ports, identity keys, Git repositories and Codex profiles **on one machine**.

Two local builds with recompilation produced the same SHA-256 digest for the bundled x64 executable. Use the same compiler, target, linker and locked inputs to compare it. CI also builds with the runner's default Windows toolchain, so its independent package can have different bytes.

```text
8093d77607cd8da31a6e93dccda72f383b0883edcba11705f5d7a7a1870ca535  plugin/bin/chatseam.exe
```

## Reproduce the checks

Run these in PowerShell from the checkout. Install the tested CLI for native probes. The mock Responses endpoint binds only to loopback. The scripts use synthetic prompts, remove inherited provider variables, and create separate Codex homes. No account login is needed for the mock model. The optional GitHub check needs a network connection to download the public marketplace.

```powershell
cargo fmt --all --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --all-targets
.\scripts\build.ps1
.\scripts\build.ps1 -Verify
python scripts/probe.py
python scripts/qa_native_fallback.py
python scripts/ui-mcp-smoke.py plugin/bin/chatseam.exe
python scripts/simulate.py plugin/bin/chatseam.exe
python scripts/qa_offline.py plugin/bin/chatseam.exe
python scripts/qa_organization.py plugin/bin/chatseam.exe
python scripts/qa_switch.py plugin/bin/chatseam.exe
python -m pip install psutil==7.2.2
python scripts/qa_transfer.py plugin/bin/chatseam.exe
python scripts/qa_uninstall.py
python scripts/install-test.py
python scripts/install-test.py --github
npm ci --ignore-scripts
npm test
node scripts/panel-test.mjs
python scripts/package.py
```

| Check | Evidence |
| --- | --- |
| Rust tests | Invalid paths, hard links, credential examples, ignored files, local edits, version vectors, conflicts, damaged blocks, unsupported schema, rollback, private address ranges, Noise pairing, reconnect and revocation. A 2,048-message test excludes the unfinished final turn. |
| Native probe | Source and destination app-servers, sanitized import, duplicate refusal, title, resumed next turn, model request containing earlier context, recovery copy and reconstructed legacy turns. The context-only driver is marked ignored in normal Rust test runs and invoked separately by the probe. |
| MCP smoke | Stdio initialize, tool/resource inventory, dashboard, declined and accepted consent, structured settings round trip, rejected unknown settings, mention lookup, pause/resume and disabling. The app-server test also reads the settings layout, mention and resource. The switch test uses a paired device mention as its target. |
| Two helpers | Real Noise sessions on loopback, matching code, bad code rejection, both approvals, confirmation after persistence, native projection and offline browsing. Two-sided file opt-in, ignore rules, offline conflicts and reverse updates. |
| Offline changes | Actual concurrent saved Codex turns, distinct equal-title chats, pins, archive state, fork IDs and forced termination and restart of a disposable helper with trust preserved. |
| Organization and deletion | Reordered native projects, checked marker metadata, renamed a custom section and verified color and membership. A laptop-only project reached the desktop. A matching sibling folder was linked automatically. Changing the local folder left the other PC's association intact. After deleting a synthetic source chat through Codex, the destination and recovery copy retained its messages. |
| Switching | Missing-folder block, mapped working directory, dirty Git and revision warnings, destination inbox and earlier context in a follow-up turn after the source helper and MCP process shut down. The local test client asks Codex to create one marker in the destination test folder and verifies the source stays unchanged. |
| Large transfer | Round trip of the actual bytes of a saved PNG. Killed a receiving helper during a 24 MiB file transfer, verified no partial destination appeared, restarted it, checked an existing block was reused, and compared the full result byte for byte. |
| Installation | In one fresh Codex app-server process, add the marketplace, check both previews, install and discover the dashboard before opening any chat. Repeat via the CLI and check the current thread ID, HTML resource, marketplace upgrade and plugin removal. Separately test local opt-in and full uninstall while preserving the Codex profile. |
| Sidebar | In a fresh profile, before starting a thread, request the unfiltered tool catalog and dashboard HTML from app-server. Check the global entrypoint, both icon payloads and the optional chat skill. Test PowerShell 7 install and update with desktop launch suppressed. Validate each transparent icon at 16 px in Edge. Desktop rendering and automatic pinning remain separate checks. |
| Interface | Fixture host with 42 tool calls, live theme changes, narrow widths down to 320 px, keyboard navigation, conflict excerpts and a blocked workspace. The separate panel test loads HTML from the bundled executable and uses two real helpers to prepare and continue a synthetic chat. |

The full removal check needs PowerShell 7. The file transfer test uses psutil to select only the test process in its own temporary directory. One eight-second idle sample of the release helper with one synchronized conversation used about 11 MiB of working memory. This excludes the Codex app-server and panel. Large libraries, filesystem activity and antivirus software can change the result.

The switching test exercises the local app-server's `thread/shellCommand` in a disposable profile. This command runs outside the thread sandbox. The script checks the exact temporary working directory before one exclusive file creation. The plugin does not offer a remote shell or call this method.

## Interface captures

These dark-mode captures show the shipped ChatSeam panel in a local MCP Apps test host. The gallery uses example data. The cover places two instances of the panel in illustrated hardware frames.

<p align="center">
  <a href="../plugin/assets/overview.png"><picture>
    <source media="(max-width: 520px)" srcset="images/dashboard-mobile.png">
    <img src="../plugin/assets/overview.png" width="680" alt="The studio desktop is connected to the travel laptop. Conversations, projects and attachments are enabled.">
  </picture></a>
</p>

| Setup | Working across computers |
| --- | --- |
| [Enable ChatSeam](images/setup-consent.png) | [Browse conversations](images/conversation-browser.png) |
| [Check the pairing code](images/pairing-verification.png) | [Choose a device](../plugin/assets/devices.png) · [Narrow view](images/device-selector-dark-mobile.png) |
| [Map a project](images/project-settings.png) | [Review the destination](images/handoff-review.png) |
| [Set sync options](images/settings.png) | [Open a prepared chat](images/prepared-conversations.png) |
| [See previous versions](images/versions-mobile.png) | [Resolve a conflict](images/conflict-review.png) |

### Handoff demonstration

<p align="center">
  <img src="images/device-switch.gif" width="480" alt="A desktop prepares a conversation and a laptop opens its saved history.">
</p>

The demo uses nine captures from the packaged panel. The test pairs two helpers, prepares a conversation, switches the panel to the receiving helper, and checks that the original message reaches the mock provider in a follow-up turn. Both profiles run on one Windows PC.

To reproduce the images, install the locked Node dependencies and run the following commands. Edge is the default browser. Set `CHATSEAM_BROWSER` to use another Chromium executable. The last command requires FFmpeg on PATH to encode the GIF.

```powershell
node scripts/readme.mjs
node scripts/panel-test.mjs --demo
```

## Remaining manual checks

- Pair physical Windows PCs on a private LAN. Test device discovery, Windows Firewall, user login, sleep, adapter changes, wake and reconnect.
- Verify desktop-specific layout, native composer mention, panel entrypoints and the registered deep link in a disposable Windows user account. Stdio and browser tests cannot establish exact desktop rendering.
- Check authenticated real-provider conversations, larger production libraries and version combinations. No test sent private chat data to a live model.
- Test an actual cross-host native Handoff with matching worktrees and no active task. Verify the destination host in the Codex footer before executing a command.

A passing mock-model test proves earlier text was in the next model request. It does not imply replication of model caches, all attachments, credentials, running tools or live process state.
