# Codex integration

ChatSeam uses the local Codex app-server for thread and project metadata. The
adapter reads individual session files under the selected Codex home. It never
copies the home directory, authentication files, configuration, or live SQLite
databases. The local app-server starts with plugins disabled and ChatSeam marks
its child processes to prevent recursive startup.

## Verified native restore

The native adapter is gated to Codex CLI **0.180.0-alpha.5.1** and the paginated
rollout format. Its workflow is intentionally narrow.

1. Read the thread's individual JSONL rollout inside the local sessions or
   archived sessions directory. Reject paths outside those directories.
2. Reconstruct only allowed user and assistant messages and selected turn
   lifecycle records. Remove developer instructions, tool calls and outputs,
   reasoning records, permissions, environment state, provider configuration,
   and other unknown fields. Recognizable credentials in message text are
   redacted.
3. On the destination, create a new rollout without overwriting an existing
   file. Use the destination's configured model provider and selected local
   folder. Ask app-server to resume the staged path with read-only sandbox and
   on-request approvals.
4. Reapply title, archive state, project assignment and section membership
   through app-server operations. Those values are not restored by copying a
   rollout alone.

The path-based resume interface is marked unstable in the generated Codex
protocol. ChatSeam checks the exact CLI version and rollout schema before
attempting a native restore. A failed restore removes the staged file only if
its contents are still unchanged. Codex may have created an index entry before
a failure, so preserve the ChatSeam snapshot and use the recovery controls if
the native entry is unavailable.

Native import creates an absent thread ID. An alternate UUID creates a separate
recovery conversation. The adapter never replaces or appends to an existing
live rollout. If both computers continue the same thread, retain both versions
and resolve the conflict before choosing a recovery copy. The imported thread
can continue with its preserved user and assistant text. Tool output, hidden
reasoning, prior approvals, running processes, worktrees, and machine-local
context do not migrate. The receiving Codex installation uses its own settings
and credentials. A task interrupted during handoff must be restarted explicitly.

## Explicit continuation and recovery

When a user chooses Continue, the adapter first tries a native restore on the
verified Codex version. If the source format is unsupported, the adapter can
construct a new, sanitized rollout from the saved user and assistant text on
that verified destination version. The recovered conversation appears in the
thread list with native turns and retains the text in model context. Its
synthesized timestamps reflect the recovery time. The original conversation
remains available in ChatSeam.

On another destination version, ChatSeam can attempt context-only seeding
through thread/start and thread/inject_items. No model request is made during
seeding. The injected text is available to the model after reopening the thread,
but does not appear as native transcript turns. Codex may omit an empty seeded
thread from its thread list until the first real turn. The host must provide a
way to open the returned thread ID for this fallback to be useful. If the
experimental injection method is unavailable, seeding fails.
## Other versions and attachments

Older event-based histories can be read into the offline browser. Unsupported
versions and formats are not written into Codex. The saved text can still be
viewed and used as context for a new conversation where the host permits it.
The adapter collects bounded inline PNG, JPEG and WebP data URLs when attachment
sync is enabled. It never fetches URLs or follows arbitrary paths found in chat
content. Images are stored separately and are not injected into native rollouts.
Linked files can be handled by the explicitly scoped file transfer feature.

Redaction covers common credential formats, including token prefixes, JSON and
environment assignments, JWTs, private keys, and URLs with credentials. Text
can contain arbitrary secrets that no pattern matcher can recognize. Review
sensitive conversations before pairing a device. Native restore never imports
source authentication or permission settings.

## Reproduce the test

Install Rust, Python 3, and the gated Codex CLI version. From the repository
root run **python scripts/probe.py**. The script creates temporary Codex homes,
starts a local mock Responses endpoint on loopback, and uses the actual Rust
adapter to export and restore a synthetic conversation. It checks redaction,
refusal to overwrite an existing thread, a separate recovery copy, the
restored title, two native turns, and the earlier code in the second model
request. It also checks legacy recovery into visible native turns and context-only seeding without a model call. The temporary profiles and mock server are removed afterward.

The test exercises the CLI app-server and a mock model. It does not verify the
desktop application's sidebar refresh behavior or a physical second computer.
If the installed CLI differs, native import fails closed and the test reports
the incompatibility.

## Protocol observations

The installed CLI generates TypeScript and JSON schemas through
codex app-server generate-ts and generate-json-schema. Relevant methods include
thread/list, thread/read, thread/turns/list, thread/items/list, thread/resume,
thread/name/set, thread/archive, thread/unarchive, thread/metadata/update,
project/list, project/create, project/update, project/move,
threadSection/list, threadSection/create, threadSection/update and
thread/section/move. The project and section APIs should be treated as
version-dependent and checked before use.

The native handoff documented by OpenAI uses a connected SSH host and matching
saved Git project. It can interrupt an active response and move a Git worktree
to that host. ChatSeam's LAN pairing is independent of that workflow.

References

- [Codex app-server](https://learn.chatgpt.com/docs/app-server)
- [Codex remote connections and handoff](https://learn.chatgpt.com/docs/remote-connections)
- [Codex app-server source](https://github.com/openai/codex/tree/main/codex-rs/app-server)
