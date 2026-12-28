# How ChatSeam works

## Local components

```mermaid
flowchart LR
  subgraph Desktop
    Panel["Codex panel or skill"] --> MCP["ChatSeam stdio MCP"]
    MCP -->|loopback control| Helper["Local helper"]
    Helper <-->|stdio| API["Codex app-server"]
    Helper --> Vault["Version library"]
  end
  Helper <-->|Noise over LAN| Laptop["Paired laptop helper"]
```

The marketplace installs a portable plugin. The same Rust executable serves MCP and, after consent, runs headlessly from a versioned copy in the per-user data directory. A file lock limits the helper to one instance per profile. No admin service or scheduled task is registered. On the next launch of the plugin's MCP server the helper reconnects to the saved peers. A removed plugin causes a clean stop once the missing installation is detected.

The local control channel uses a loopback-only listener with a random 256-bit bearer token stored under Windows DPAPI. The LAN listener accepts a different protocol and cannot receive local management actions. The transport layer is separated from reconciliation so a future implementation could carry the same authenticated frames over another link. There is no relay today.

## Native controls

The MCP server advertises `openai/settings` and `openai/mentions` in the experimental capabilities of its MCP 2025-11-25 initialization response. A supporting host renders switches from the returned settings schema. Partial updates share the panel's preferences and file permission checks. Setup remains an explicit action. Device search uses short, stable resource references. The plugin resolves a reference only against currently paired computers. Mention search never queries saved conversations.

The panel takes typography, colors, radii, focus treatment and shadows from host style variables when supplied. It handles theme changes without reloading. The host chooses whether to render settings, search, sidebar or conversation entrypoints. Its own composer layout stays under host control. See the [extension specification](https://github.com/openai/mcp-extensions/blob/main/docs/spec.md).

The dashboard registers global and thread entrypoints in the first MCP tool catalog. Discovery needs no conversation or helper permissions. The tool and server provide embedded light and dark PNGs for [MCP app labels](https://github.com/openai/mcp-extensions/blob/main/docs/spec.md#icon). The sidebar mark has no background so a host can tint it. Regenerate the PNGs from `plugin/assets/sidebar.svg` with `node scripts/sidebar-icons.mjs --write`. The marketplace uses the same symbol on a graphite tile.

## Collecting changes

The helper listens for filesystem changes to session directories, the local state database and registered file roots. It groups bursts of notifications into a single scan. Watchers remain attached while a scan runs. A database event during capture schedules one follow-up query, limiting repeated notifications from the helper's own app-server. A scan after a quiet interval catches missed events. Database notifications only trigger app-server queries. ChatSeam never writes a Codex database or copies a SQLite file.

The adapter pages through active and archived thread listings and reads individual bounded rollouts. It uses file size, modification time and metadata to avoid reparsing unchanged chats. Names, section IDs, project IDs, ordering and archive state are handled separately from the native rollout. Local maps retain the native IDs selected by that computer. The portable conversation ID is its source UUID. A manually continued copy gets an independent ID.

A session adapter checks the local CLI and source layout. It reconstructs a small allowed subset of saved message and turn records in a temporary file. The file is atomically installed without replacement under the destination's sessions directory. Codex loads it using the experimental path form of thread/resume. Later turns on an existing ID stay in the library until a separate copy is requested. [Native evidence and fallback](native.md)

## Negotiating and applying updates

1. After mutual authentication, both peers exchange category choices and opted-in project IDs. A device can narrow the transfer independently. Files are off by default.
2. Compare manifest digests. If they differ, exchange eligible heads and request only missing SHA-256 blocks. Each block contains at most 48 KiB. A verified block survives a cancelled transfer and can be reused after reconnecting.
3. Validate lengths, hashes, paths and content. Received blocks do not change the active library until all requested data has arrived. A conversation or file may contain at most 128 MiB. A manifest is capped at 32 MiB.
4. Reconcile against the latest committed index using per-item version vectors. A descendant advances the local head. Concurrent different edits create a conflict. Identical content joins the vectors. A user's resolution joins both branches and increments the local counter.
5. Persist a checksummed index and the last verified index by atomic replacement. A successful exchange requires both peers to acknowledge storage. Projection into the native application follows separately. Changes are applied by individual app-server operations. They do not form one global transaction across Codex and both computers.
6. Apply new or updated files only inside enabled local roots and compare the last local hash before replacement. A removed file is marked missing locally and never causes a remote delete. Project-file replacement uses a temporary file and an adjacent recovery name for the previous contents. An interruption between the two renames may leave a hidden `.chatseam-*.bak` file for recovery.

## Selecting a device

The panel registers global and thread entrypoints. Codex can include the originating thread UUID in MCP metadata. A device menu inside the saved conversation makes a preflight request over the existing authenticated connection. It compares eligible workspace contents and Git revision through an aggregate digest and checks uncommitted changes. A comparison stops at 10,000 files or 128 MiB and reports uncertainty. A missing project mapping blocks preparation. Git and file differences are warnings. The user can opt into text transfer or reconcile Git separately.

The receiver checks the requested revision again. It reuses a matching local thread when its workspace matches or creates a new local copy. Its prepared list contains up to 20 recent entries. Only a separate local action opens a known prepared UUID with `codex://threads/<id>`. The original chat's host never changes in this flow. A peer can request preparation of an already synchronized revision, never arbitrary command execution, a model turn or opening the destination UI.

The helper checks recent saved events for an unfinished turn. This signal is incomplete. An independent app-server can report a desktop thread as unloaded during an active turn. ChatSeam therefore asks the user to confirm the source is idle. It never interrupts or restarts a turn. Native Codex Handoff is a distinct desktop operation available to eligible connected projects. The ChatSeam skill explains when to use that tool.

## Recovery

Disable the helper before a manual repair. A failed storage integrity check stops startup. To recover the previous ChatSeam index from an extracted package or checkout, run the command below while the helper is stopped.

```powershell
.\plugin\bin\chatseam.exe restore-index
```

The command acquires the profile lock, checks the backup schema, verifies referenced content, preserves the current bytes separately and restores the previous index. It does not roll back Codex's own databases, change account credentials or recover bytes that were never synchronized. For an individual conversation, prefer **Versions** inside the plugin.

## Design evidence

- The [app-server protocol source](https://github.com/openai/codex/tree/fbcfc5c19f3a8a77f6c282f4ef7a792c1849fc16/codex-rs/app-server-protocol) and locally generated schema exposed different levels of stability across methods. The installed CLI decided which operations were tested.
- [OpenAI MCP Extensions](https://developers.openai.com/plugins/build/extensions) documents the global and thread side-panel entrypoints. [Codex deep links](https://learn.chatgpt.com/docs/reference/commands) describe local threads. They do not let an external plugin inject arbitrary native composer controls.
- [Codex Handoff](https://learn.chatgpt.com/docs/remote-connections) requires a connected destination and matching saved Git project. Neither the remote-control client API nor adding an execution environment to a running turn is a supported general-purpose sync transport.
- [BTWN](https://github.com/iaMO3/BTWN/tree/688e9fc72d835640446e19c64c6a3693a65269ec) provided a useful comparison for offline and folder matching behavior. ChatSeam uses a separate version library and app-server operations to avoid replacing live Codex state.
