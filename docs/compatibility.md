# Compatibility

| Component | Current behavior |
| --- | --- |
| Platform | Windows x64. Rust builds use a local Codex CLI on PATH. Other operating systems are outside the tested package. |
| Marketplace | Portable `plugin.json` and `mcp.json`, with a GitHub catalog under `.agents/plugins`. A private checkout requires authenticated Git access. |
| Sidebar | The installer requests the dashboard through the [global entrypoint deep link](https://github.com/openai/mcp-extensions/blob/main/docs/spec.md#deep-links). Codex controls refresh timing, pinning and overflow. A local plugin cannot force a permanent pin through the documented API. |
| CLI tested | `0.180.0-alpha.5.1`. The test uses this installed CLI's own generated schema and app-server. |
| UI | MCP Apps HTML panel with global and thread entrypoints, structured plugin preferences and device mentions. A compatible client decides which surfaces to display. The installed skill also supports tool-driven chat interactions. Direct placement beside the model picker is unavailable in the documented plugin APIs. |
| New native conversation | Gated to verified paginated sessions and the exact installed version. A separate local thread may be necessary when the working directory differs. |
| Existing conversation | New turns stay versioned in the offline library. Replacing an existing rollout while Codex is running is unsafe. Choose Continue to make a local copy. |
| Older saved formats | Readable legacy user and assistant events can be recovered as reconstructed turns on the tested host. A host supporting only item injection may get model context with no prior visible turns. Some CLI versions lack required project, section or thread methods. |
| Forks and ordering | Distinct fork IDs and source lineage are kept in the library. Codex may show imported forks as independent chats. Native recency can change after import. Section ordering and pins use app-server operations. |
| Projects | Project names, supported color and marker metadata, order and membership. Desktop-only settings such as widths, window layout and local trust are left alone. Review initial matches when two unrelated projects have identical names and folder basenames. |
| Attachments | Inline PNG, JPEG and WebP data in supported saved user messages. Up to 64 images per thread and 8 MiB each, subject to the 128 MiB item limit. View them in ChatSeam. External links, arbitrary local files, generated artifacts and native image reattachment are not guaranteed. |
| Files | Both sides must enable each project. UTF-8 text up to 128 MiB per file. No binary mirroring, branch checkout, executable mode transfer or deletion propagation. |
| Device switching | The plugin can prepare local execution on a selected paired device and check the workspace. It cannot rebind the original chat. Open the prepared chat there. Native Codex Handoff is available independently for qualifying hosts and projects. |

## Choosing a workflow

| Need | ChatSeam | Native Codex Handoff | BTWN |
| --- | --- | --- | --- |
| Read previously synchronized chats without the source PC | Local message library | Requires a completed handoff to the chosen host | Local copies after transfer |
| Pairing and transfer | Compare codes inside Codex, background LAN exchange | Codex Connections, same Git repository and saved subdirectory | Windows application, pairing file or external drive |
| Source files | Optional text sync per project | Git state and destination worktree | Project files, network or USB modes |
| Running work | No execution or interruption by ChatSeam | Can interrupt the current response | Saved state, with Codex closed for transfer |

The comparison uses [OpenAI's handoff guide](https://learn.chatgpt.com/docs/remote-connections) and [BTWN's documented Windows workflow](https://github.com/iaMO3/BTWN/tree/688e9fc72d835640446e19c64c6a3693a65269ec). Review current versions before choosing a workflow.

## Distribution

The plugin is prepared as a desktop-only package with local stdio, setup inside the dashboard, an optional chat skill and no bundled lifecycle hooks. Public directory eligibility, verification of publisher information, public policy URLs and review remain separate work. See the [submission guide](https://developers.openai.com/plugins/deploy/submission). Nothing has been submitted.
