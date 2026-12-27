# Security

## Reporting

Send a private security advisory through GitHub if available, or contact the maintainer privately through the repository. Do not put chats, pairing codes, keys, paths, credentials or project data into public issues. Include the ChatSeam and Codex versions and the smallest synthetic reproduction.

## Trust boundaries

- Pair only computers you own and control on a trusted LAN. Check every digit on both screens. Device names and discovery records are untrusted.
- The transport uses Noise XX with X25519, ChaCha20-Poly1305 and BLAKE2s via `snow`. Approved static public keys are pinned. Authorization is checked during application I/O. Disconnect on both computers to revoke trust. [Protocol](docs/protocol.md)
- The stdio MCP server controls a single helper per profile through an authenticated loopback socket. A random control token and the device secret are protected by Windows DPAPI. Software already running as the same Windows account is inside the trust boundary.
- The plugin asks for consent to start. It requests confirmation through MCP form elicitation when the client advertises it. Other hosts rely on their tool permissions, the setup dialog and explicit user instructions. Treat the plugin as privileged. Do not auto-approve requests from untrusted conversations.
- Received data cannot supply a shell command, model endpoint, local authorization or an arbitrary absolute write destination. Device switching never runs a prompt or interrupts a task. A locally confirmed action opens a known prepared UUID with the registered Codex URL handler.
- Text file sharing requires local opt-in for the project and global file setting on both computers. Incoming paths are checked again against the receiving computer's exclusions. Deletion is not propagated. Local edits are compared to the last projected hash before replacement. The registered folder remains a trusted workspace. Do not opt in to sharing untrusted repositories.
- The helper filters common credential formats, rejects sensitive filenames and reconstructs native sessions from allowed fields. Users can put arbitrary confidential material in chat text, images or ordinary source files. Heuristics cannot guarantee removal. Treat all selected content as visible to every paired computer and inspect files before building or executing them.

## Release status

This is an unsigned Windows x64 alpha with no independent cryptographic audit. The storage and wire protocols are versioned. Native creation depends on a tested Codex version and session schema. The helper does not overwrite live Codex databases. Back up sensitive work before evaluating a new version. See [verification](docs/verification.md) and [known limitations](docs/compatibility.md).

