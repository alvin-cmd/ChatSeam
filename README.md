<h1 align="center">
  <img src="plugin/assets/chatseam.svg" width="40" height="40" align="top" alt=""> ChatSeam
</h1>

<p align="center">
  <strong>Pick up where you left off.</strong><br>
  Keep your saved Codex conversations and projects on both Windows computers.<br>
  Once a chat has synced, you can continue it with the other computer switched off.
</p>

<p align="center">
  <a href="#install"><img alt="Install ChatSeam" src="docs/images/install.svg" height="36"></a>
  <a href="docs/guide.md"><img alt="Documentation" src="docs/images/docs.svg" height="36"></a>
  <a href="#get-started"><img alt="Get started" src="docs/images/start.svg" height="36"></a>
</p>

<p align="center">
  <picture>
    <source media="(max-width: 580px)" srcset="docs/images/dashboard-mobile.png">
    <img src="docs/images/hero.svg" width="960" alt="Desktop and laptop with matching project conversations, connected over an encrypted local network.">
  </picture>
</p>

<p align="center">
  <a href="docs/compatibility.md">Compatibility</a> ·
  <a href="docs/verification.md">Test results</a> ·
  <a href="PRIVACY.md">Privacy</a> ·
  <a href="docs/architecture.md">How it works</a>
</p>

> [!IMPORTANT]
> **Windows x64 alpha.** Native session creation is tested on Codex CLI `0.180.0-alpha.5.1` with paginated history. Other versions may offer only the saved message browser and context recovery. Test with disposable profiles first. The unsigned build has not been verified on two physical computers.

## Install

On **each computer**, use a Git account with access to the private repository. Paste these lines into PowerShell to install ChatSeam and open its dashboard in Codex.

```powershell
codex plugin marketplace add alvin-cmd/ChatSeam
if ($LASTEXITCODE -eq 0) { codex plugin add chatseam@chatseam }
if ($LASTEXITCODE -eq 0) { Start-Process 'codex://plugins/chatseam@chatseam/app/chatseam_dashboard?path=%2F' }
```

Return to **ChatSeam** from the Codex sidebar. If it's hidden, look under **More → Customize sidebar**. Codex controls which apps stay pinned. You can also open **Get started → ChatSeam** in the plugin's settings on supported versions. No chat prompt, external dashboard or ChatSeam account is required.

Already have the marketplace ZIP? Extract it and run `./scripts/install.ps1 -Local` in PowerShell 7. See the [installation guide](docs/guide.md#install-or-update) for updates and troubleshooting.

## Get started

1. **Enable ChatSeam.** Review the local permissions on each computer. Give them recognizable names.
2. **Pair once.** Choose **Pair computer** on both machines on the same private network. Compare all eight digits before approving on each screen.
3. **Check the first sync.** Wait for the last successful synchronization time. Open **Conversations** on the laptop and verify the chat is there before turning off the desktop.
4. **Continue.** Open the conversation and choose **Continue on this PC** in the device menu. Check the project folder, then open the prepared thread in Codex.

Project file transfer starts **off**. A matching local checkout works without transferring the source. When both computers opt in, ChatSeam can synchronize eligible text files and preserve conflicting versions. [Set up a project folder](docs/guide.md#map-a-project).

<p align="center">
  <a href="docs/images/dashboard-light.png"><picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/dashboard-dark.png">
    <img src="docs/images/dashboard-light.png" width="710" alt="ChatSeam dashboard with two paired computers and independent synchronization settings.">
  </picture></a>
</p>

## Choose the computer for your next task

<p align="center">
  <a href="docs/images/device-selector.png"><img alt="Open device menu showing this PC and paired computers" src="docs/images/device-selector.png" width="47%"></a>
  <a href="docs/images/handoff-review.png"><img alt="Workspace comparison and project checks before continuing" src="docs/images/handoff-review.png" width="47%"></a>
</p>

The device menu lives in ChatSeam's conversation footer. OpenAI's plugin interfaces expose a conversation side panel on compatible hosts. They don't expose a slot next to the native model picker. The screenshots show the shipped panel running in a test host with example data.

For a connected matching Git project, use Codex's native **Hand off** when available. For other paired computers, ChatSeam checks the destination, flags workspace differences, and prepares a local thread. **Open the prepared conversation on the destination** before issuing commands. The original conversation keeps its host. No process or unfinished turn migrates.

<details>
  <summary>Watch a conversation move from a desktop to a laptop</summary>
  <p align="center">
    <img src="docs/images/device-switch.gif" width="640" alt="The current conversation opens in ChatSeam. The user chooses Travel laptop, reviews the mapped folder and confirms the original task has stopped. The laptop prepares a new thread.">
  </p>

  Six captures from the packaged panel in an MCP test host. The test pairs two disposable Codex profiles, prepares the conversation and verifies that the next turn on the destination includes the earlier message. [Reproduce the demonstration](docs/verification.md).
</details>

## What synchronizes

| What travels | How it works |
| --- | --- |
| Saved conversation | User and assistant messages, titles, recorded times, archive state and supported inline images. Tool output and hidden instructions are excluded. |
| Organization | Projects, supported appearance fields, ordering, custom sections, pins and membership through the local app-server. |
| Later turns | New versions stay in the local library. Use Continue when an existing native thread is behind. ChatSeam never replaces a live session. |
| Files | Both sides opt in per project. Eligible UTF-8 files use incremental, verified transfers. |
| Recovery | Review concurrent edits, keep either version, or restore a previous saved conversation. Local removals do not delete the other computer's copy. |

## Build and verify

Use an x64 Windows Rust toolchain, Git and Python 3.11 or newer. The Codex probes use a local mock model with disposable homes.

```powershell
cargo test --locked --all-targets
.\scripts\build.ps1
python scripts/install-test.py
python scripts/simulate.py plugin/bin/chatseam.exe
python scripts/qa_switch.py plugin/bin/chatseam.exe
python scripts/package.py
```

See the [verification guide](docs/verification.md) for all checks, [security notes](SECURITY.md) for the trust model, and [removal instructions](docs/guide.md#remove-chatseam) for cleanup.

[MIT license](LICENSE) · [Dependency notices](THIRD_PARTY_NOTICES.md) · [Contributing](CONTRIBUTING.md)
