# Verification

The local Windows x64 test environment used Codex CLI `0.180.0-alpha.5.1`, Rust `1.101.0` with MinGW, Python 3.14 and Edge through Playwright. The two computers in the integration checks are separate processes, data directories, ports, identity keys, Git repositories and Codex profiles **on one machine**.

## Reproduce the checks

Run these in PowerShell from the checkout. Install the tested CLI for native probes. The mock Responses endpoint binds only to loopback. The scripts use synthetic prompts, remove inherited provider variables, and create separate Codex homes. No account login is needed for the mock model. The optional GitHub check requires private repository access.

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
python scripts/qa_switch.py plugin/bin/chatseam.exe
python scripts/install-test.py
python scripts/install-test.py --github
npm ci --ignore-scripts
npm test
python scripts/package.py
```

| Check | Evidence |
| --- | --- |
| Rust tests | Invalid paths, credential examples, ignored files, locally edited files, version vectors, conflicts, damaged blocks, rollback, private address ranges, Noise pairing, reconnect and revocation. |
| Native probe | Source and destination app-servers, sanitized import, duplicate refusal, title, resumed next turn, model request containing earlier context, recovery copy and reconstructed legacy turns. The context-only driver is marked ignored in normal Rust test runs and invoked separately by the probe. |
| MCP smoke | Stdio initialize, tool/resource inventory, dashboard, consent flow, settings, pause/resume and disabling. |
| Two helpers | Real Noise sessions on loopback, matching code, bad code rejection, both approvals, confirmation after persistence, native projection and offline browsing. Two-sided file opt-in, ignore rules, offline conflicts and reverse updates. |
| Offline changes | Actual concurrent saved Codex turns, distinct equal-title chats, pins, archive state, fork IDs and forced termination and restart of a disposable helper with trust preserved. |
| Switching | Missing-folder block, mapped working directory, dirty Git and revision warnings, destination inbox, native continuation retaining the marker and local preparation with the source paused. |
| Installation | Native Codex CLI installation into a fresh profile, connected MCP tool listing, current thread ID, dashboard response, HTML resource and plugin removal. |
| Interface | The actual HTML/JS with an MCP test host and example data. Light, dark, compact widths, keyboard navigation and interaction assertions. |

## Interface captures

Run `node scripts/ui-test.mjs --screenshots` to capture the panel in the local fixture host. Set `CHATSEAM_BROWSER` to an installed Chromium executable if Edge is unavailable.

| Overview | Device selector |
| --- | --- |
| [![Light dashboard](images/dashboard-light.png)](images/dashboard-light.png) | [![Device menu](images/device-selector.png)](images/device-selector.png) |
| [![Dark dashboard](images/dashboard-dark.png)](images/dashboard-dark.png) | [![Handoff review](images/handoff-review.png)](images/handoff-review.png) |

[Setup](images/setup-consent.png) · [Pairing](images/pairing-verification.png) · [Conversations](images/conversation-browser.png) · [Project options](images/project-settings.png) · [Settings](images/settings.png) · [Conflict](images/conflict-review.png) · [Compact versions](images/versions-mobile.png)

## Remaining manual checks

- Pair physical Windows PCs on a private LAN. Test device discovery, Windows Firewall, user login, sleep, adapter changes, wake and reconnect.
- Verify desktop-specific layout, native composer mention, panel entrypoints and the registered deep link in a disposable Windows user account. Stdio and browser tests cannot establish exact desktop rendering.
- Check authenticated real-provider conversations, larger production libraries and version combinations. No test sent private chat data to a live model.
- Test an actual cross-host native Handoff with matching worktrees and no active task. Verify the destination host in the Codex footer before executing a command.

A passing mock-model test proves earlier text was in the next model request. It does not imply replication of model caches, all attachments, credentials, running tools or live process state.

