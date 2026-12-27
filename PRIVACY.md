# Privacy

ChatSeam runs as a local Codex plugin and a per-user background helper. There is no ChatSeam account, hosted relay, analytics service or advertising SDK. GitHub serves installation files. Codex and your chosen model provider have their own network and privacy settings.

## What stays on the computer

The helper keeps settings, device trust, version metadata and content-addressed blocks in a profile-specific folder under `%LOCALAPPDATA%\ChatSeam`. The folder name is derived from the local Codex home. Windows DPAPI protects the private pairing key and local control secret. **Conversation history, project names, metadata and recovery blocks are readable by your Windows account.** Use disk encryption and a private Windows account. Protect backups to the same standard as the originals.

ChatSeam reads saved conversation files and queries the local Codex app-server. It does not copy Codex authentication, API configuration, hidden developer instructions, model reasoning, shell output, approval rules, live processes, or an entire profile. The Codex app-server itself uses its normal local account configuration. File sharing is off by default.

## What paired computers receive

With the default settings, trusted peers can receive saved user and assistant messages, names and identifiers, project and section organization, a folder basename for mapping, timestamps, and supported inline images. Message text may contain paths or sensitive personal information. Pattern matching removes recognizable credential formats. It cannot recognize every possible secret or anything printed inside an image. Turn off categories that contain information you cannot share. Use only computers authorized to hold the entire selected history.

When you opt into files on both computers, the helper can exchange eligible project-relative paths and text. Device switching can compare eligible working files locally even with file transfers off. It sends a combined comparison digest, count and status flags. It does not send source file contents for that comparison.

Local multicast announcements include the device label, public pairing key and network endpoint. Nearby computers can observe these announcements and connection timing. Choose a device name you are comfortable advertising.

## Codex and retention

Opening ChatSeam through a model-visible tool can put the returned data into the current Codex conversation. Composer mention search returns the ChatSeam entry, computer labels, availability and device references. It does not search conversation titles, messages, file paths or project data. Opening a chat or continuing with a model is governed by your Codex settings. The helper does not submit prompts to a model for synchronization or preparation.

The local library retains versions until removed. Removing a peer stops new transfers. It cannot recall data already saved elsewhere. [Disable or erase ChatSeam](docs/guide.md#remove-chatseam) on each computer separately. Changes already made to a Codex library or project folder survive plugin removal.
