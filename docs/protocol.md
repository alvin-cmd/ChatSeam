# LAN transport

ChatSeam discovers peers using multicast DNS on the local network. The service
name is `_chatseam._tcp.local.`. Announcements contain a device name, a public
key and a port. These values are public to the local network and may be forged.
Discovery never grants trust. When multicast is unavailable, pairing can use a
local IP address and port.

## Pairing and encryption

Each installation has its own persistent X25519 key. TCP connections use
`Noise_XX_25519_ChaChaPoly_BLAKE2s` through the `snow` library. The handshake
authenticates possession of each static key and establishes fresh transport
keys. ChatSeam displays an eight-digit code derived from the completed
handshake transcript on both devices. Compare the codes on the two screens
before approving. Each device must approve while its pairing window is open.
An unmatched code, rejection, expired window or failed handshake must be
treated as a failed pairing. The code is a short authentication string, so
compare all eight digits and reject unexpected requests.

After both approvals, each installation remembers the other's public key.
Subsequent connections require that key. Removing a device from the trusted
list prevents further application messages on existing and new connections.
While paused, every transfer authorization check fails. Resuming permits
transfers with saved peers again. No private identity key is sent.

## Framing and limits

Each TCP frame has a two-byte big-endian length followed by that many bytes.
Handshake frames contain no application payload. After the handshake, every
frame is an authenticated Noise transport message. Plaintext is limited to
65,519 bytes per message. Noise tracks independent send and receive nonces and
rejects invalid ciphertext. The first encrypted messages exchange a protocol
version, device name and listener port, followed by each side's approval.
Conversation and file data are passed to the synchronization layer only after
the peer's key has been trusted.

The Windows helper listens on IPv4 TCP port 48329. Discovery selects private
or link-local IPv4 addresses. Loopback is used for isolated simulations.
Connections use bounded handshake and I/O timeouts, a limited number
of worker threads and one active session per peer. Discovery is event-driven.
The reconnect scheduler also retries configured peers every 30 seconds and
can be woken when local data or settings change. Network firewalls may require
allowing inbound traffic on a private network.

## Scope and limitations

ChatSeam does not provide Internet relay, account authentication or remote
access. It does not conceal device names, network addresses, connection
timing or approximate message sizes from observers on the LAN. Local network
access alone does not grant access to conversation data. A compromised trusted
device can read the data it receives. Pair only devices you control.

The transport authenticates devices, not Codex accounts. The synchronization
layer independently negotiates enabled data categories and validates content
before storing it. The transport does not migrate running processes.

## Verification

The transport unit tests exercise real TCP loopback connections with two
independent identities. They check matching codes, explicit rejection,
encrypted application messages, reconnects, revocation and address filtering.
They do not establish physical-device compatibility or test a particular
firewall or multicast network. Run `cargo test --locked` from the repository
root. Test multicast discovery and firewall behavior on the intended LAN
before relying on a deployment.

The cryptographic design follows the
[Noise specification](https://noiseprotocol.org/noise.html). The implementation
uses [snow](https://docs.rs/snow/) and
[mdns-sd](https://docs.rs/mdns-sd/).
