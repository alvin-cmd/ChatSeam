# Using ChatSeam

## Install or update

Use the Codex desktop app on each Windows x64 computer. While ChatSeam is private, Git on each PC must be able to read [alvin-cmd/ChatSeam](https://github.com/alvin-cmd/ChatSeam).

1. Open **Plugins → Add → Add a marketplace**.
2. Enter `alvin-cmd/ChatSeam` in **Source**. Leave the other fields at their defaults and select **Add marketplace**.
3. Choose **ChatSeam** in the marketplace and select **+** to install it.
4. Open **ChatSeam** from the sidebar, select **Enable ChatSeam** and review the local permissions.

The [setup screen](images/setup-consent.png) explains what the background helper can read and share. Installation alone leaves synchronization off. The helper is included in the plugin.

### Install from the CLI

If your desktop version doesn't offer **Add a marketplace**, run these two commands in PowerShell.

```powershell
codex plugin marketplace add alvin-cmd/ChatSeam
codex plugin add chatseam@chatseam
```

Open ChatSeam in the Codex sidebar. To jump straight to its dashboard from PowerShell, use the [desktop app link](https://github.com/openai/mcp-extensions/blob/main/docs/spec.md#deep-links).

```powershell
Start-Process 'codex://plugins/chatseam@chatseam/app/chatseam_dashboard?path=%2F'
```

### Install offline

Extract the Windows marketplace ZIP and keep the hidden `.agents` folder. Open PowerShell 7 in the extracted folder and run `./scripts/install.ps1 -Local`. Keep the folder in place so Codex can find the marketplace. If script execution is restricted, use the two CLI commands above with the full path to the extracted folder in place of `alvin-cmd/ChatSeam`.

### Update ChatSeam

From a GitHub checkout, run `./scripts/install.ps1` in PowerShell 7. It refreshes the GitHub marketplace, checks the installed files and requests the dashboard. Use `-NoOpen` to stay in the current window.

For a manual GitHub update, run `codex plugin marketplace upgrade chatseam`, then `codex plugin list --marketplace chatseam`. If the new version is still missing, run `codex plugin add chatseam@chatseam`. An update preserves device trust. Uninstalling with data erasure removes it.

### Troubleshooting

| What you see | What to do |
| --- | --- |
| Repository unavailable | Check that Git on this PC has access to the private repository. If you use SSH, enter `git@github.com:alvin-cmd/ChatSeam.git` as the marketplace source. |
| Marketplace already exists | Choose ChatSeam in the existing marketplace. If it's already installed, follow [Update ChatSeam](#update-chatseam). |
| No sidebar entry | Check **More → Customize sidebar**. Where available, you can also open the ChatSeam plugin details and choose **Get started → ChatSeam**. The host controls pinning. |
| Old icon or Windows file lock | Let active tasks finish, reopen Codex and check the version. If needed, rerun the update. |
| No graphical dashboard | Try a local desktop workspace. Clients that only support tools can use **@ChatSeam** in a conversation. |

## Open ChatSeam

Open **ChatSeam** from the sidebar to review devices, saved conversations, projects and settings. The optional **@ChatSeam** mention also works in a chat. Mentioning a paired computer selects a candidate for a workspace check. It never authorizes switching or starts a task.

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
