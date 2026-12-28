# Using ChatSeam

## Install or update

Use Windows x64 on both computers. You need Codex with local plugins and a working Git login that can read this private repository. In PowerShell, install from GitHub and open the dashboard in Codex.

```powershell
codex plugin marketplace add alvin-cmd/ChatSeam
if ($LASTEXITCODE -eq 0) { codex plugin add chatseam@chatseam }
if ($LASTEXITCODE -eq 0) { Start-Process 'codex://plugins/chatseam@chatseam/app/chatseam_dashboard?path=%2F' }
```

For a GitHub installation or update from a checkout, run `./scripts/install.ps1` in PowerShell 7. For an offline installation, extract the marketplace ZIP, keep its hidden `.agents` folder and run `./scripts/install.ps1 -Local` from that folder. Add `-NoOpen` to skip launching Codex. If scripts are restricted, use the commands above and substitute the absolute extracted folder for the GitHub shorthand when offline.

For a manual GitHub update, run `codex plugin marketplace upgrade chatseam`, then check `codex plugin list --marketplace chatseam`. Only run `codex plugin add chatseam@chatseam` if the new version is missing. Windows may block replacing the same version while Codex is using it. A removed plugin's helper checks for removal within about a minute. Disable before a clean reinstall if you want to revoke old trust.

## Open ChatSeam

Select **ChatSeam** in the sidebar. Setup, pairing and permission review happen inside the dashboard. Opening it leaves synchronization off until you approve setup.

- If ChatSeam is hidden, look under **More → Customize sidebar** and select ChatSeam. The host controls pinning and available space.
- On versions that show plugin settings, open the ChatSeam plugin details and choose **Get started → ChatSeam**.
- If an already running Codex still shows an old icon or hasn't discovered the plugin, reopen Codex after your active turns finish. To open the dashboard directly, use the `Start-Process` line above.
- **@ChatSeam** remains available for conversation-specific requests and clients that only support tools. You can use every setup control in the dashboard without sending a message.

On hosts that render [OpenAI's structured settings and composer mentions](https://github.com/openai/mcp-extensions/blob/main/docs/spec.md), the plugin details page can open setup and display the four synchronization switches after setup. Searching mentions for **ChatSeam** finds the plugin. Searching for a paired computer by its name selects a candidate for the next workspace check. A mention alone never starts a task or changes execution location. Availability depends on your client.

## Set up the second computer

- Enable ChatSeam on both PCs and choose a recognizable name. The helper starts on permission and wakes when Codex starts the installed MCP server. It can keep working when a chat closes. No Windows service, startup task or administrator rights are needed.
- Allow private-network access if Windows requests it. Keep the computers on a trusted LAN. Guest Wi-Fi often blocks computer-to-computer connections.
- Choose **Pair computer** on both. If discovery is blocked, enter the other computer's private IPv4 address on one side. TCP 48329 is the default. Multicast DNS uses UDP 5353.
- Approve only matching eight-digit codes on computers you control. Cancel if a code differs. Pairing windows expire in two minutes. Restart pairing on both computers if necessary.
- Check **Last synchronized** and look for the actual conversation on the receiving computer. A timestamp acknowledges saved data. Native projection may follow shortly afterward. Wait for any warning to clear before relying on a native entry.

**Pause** blocks synchronization. **Sync now** queues a new scan. **Disconnect** revokes a peer locally. Disconnect on the other computer too to remove both saved entries. Revocation cannot recall copies already transferred.

## Map a project

ChatSeam uses a stable local association after matching a project. Initially it compares the project name and folder basename, ignoring the drive and username. It can find an existing matching sibling of a registered folder when there is one clear candidate. Confirm similar names manually. An unmatched project starts without a folder. A missing folder never causes ChatSeam to create an arbitrary incoming path.

1. Open **Projects**, choose the project and select **Configure**.
2. Choose the existing local folder, such as `D:\Work\Harbor`. A project with multiple roots must be managed directly in Codex. Only one root participates in ChatSeam file sharing.
3. Keep file sync off for existing Git checkouts unless you want text changes exchanged. Enable **Project files** and opt into the individual project on **both** computers to transfer eligible files.
4. Put additional exclusion patterns, one per line, in **Settings → Advanced settings**. They follow Git ignore syntax. Negated overrides of safety rules are rejected. Verify each project and its folder before sharing.

ChatSeam respects local ignore rules on both sides. Git internals, credentials, environment files, private keys, common dependency directories, generated output, linked paths and binary project data are excluded. The conservative text scanner may skip source containing credential-like expressions. Generated files and dependencies should be rebuilt locally. Existing files are compared against the last known local version before any replacement.

## Change where the next task runs

**Native path.** For a connected destination with the same Git repository and matching saved subdirectory, use the run location in the Codex footer and choose **Hand off**. Wait for the current turn to finish. A native handoff can interrupt running work. In a separate chat you can also ask @ChatSeam to use the host's built-in handoff tool for another eligible conversation.

**Paired path.** Open the saved chat in ChatSeam. Choose a device in its footer. Review the project association, uncommitted changes and workspace difference warnings. If needed, map the folder or opt both computers into eligible file synchronization. Check again after those changes.

Confirm the original task has finished or stopped and choose **Prepare copy**. Preparation never runs a prompt. Open **Overview → Prepared conversations → Details → Open in Codex** on the selected computer. Its local Codex app runs subsequent turns. The source window remains attached to its original execution host. If the destination already has the correct saved revision and working folder, it can reuse the same thread. A different working directory or newer revision may require a new thread.

**When the source is off.** Open **Conversations** on the destination and choose **Continue on this PC**. Only previously received state is available. If project files were never transferred, map a local checkout first. You can still read saved text without a model connection. A later model turn requires a working provider on the destination.

## Recover a version

Choose **Versions** on a saved conversation, select a previous version and confirm restoration. For simultaneous edits open **Review conflict**. Check the timestamps and sizes, then compare the first differing message or file line when available. Previews are limited to 200 characters and versions up to 8 MiB. Choose the local or incoming version. If the underlying conflict changes, reopen the review. Both versions remain in local storage. Use **Continue** to open a restored version as a new native chat. When a matching imported thread is already open, ChatSeam leaves that window alone. A hidden or archived conversation can still be found in the offline library.

A damaged ChatSeam index stops the helper. Preserve the data folder before attempting repair. The current index is `index.json`, with a one-line digest followed by JSON. Its previous verified copy is `index.prev`. Use the recovery command described in [architecture](architecture.md#recovery) only after stopping the helper.

## Remove ChatSeam

In **Settings → Advanced settings**, disable ChatSeam. This stops the helper and removes trust for this installation. Then run the following in PowerShell.

```powershell
codex plugin remove chatseam@chatseam
codex plugin marketplace remove chatseam
```

For complete local removal, run `.\scripts\uninstall.ps1 -EraseData` from the extracted marketplace or checkout. This permanently deletes the selected profile's ChatSeam identity, settings, blocks and recovery versions. Without the switch, it preserves recovery data. Codex-native conversations, project organization and files already written to your projects remain under your control. No tool can remove copies on disconnected computers.

[Compatibility](compatibility.md) · [Troubleshooting and tests](verification.md) · [Privacy](../PRIVACY.md)
