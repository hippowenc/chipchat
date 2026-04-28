# Testing Guide

This document covers how to build, run, and test the P2P chat application
locally. The system consists of two binaries: a rendezvous server (`stun`) that
runs on a single host and any number of clients (`FinalProject`) that connect
through it.

## Prerequisites

- Rust 1.85+ (`rustup default stable`; verify with `rustc --version`)
- Linux/macOS shell (Windows users should run inside WSL or the dev container)
- Two or more terminal windows for multi-peer testing

## Building

```bash
cargo clean         # optional, only if you want a fresh build
cargo build --bin stun --bin FinalProject
```

The build currently takes around 1-2 minutes.

## Running the server

The rendezvous/STUN server must be running before any clients can connect.

```bash
cargo run --bin stun
```

Expected output includes a line like:

This PeerId must match `VM_PEER_ID` in `src/constants.rs`. If they don't match
(e.g. `src/user/stun.key` was deleted), copy the printed PeerId into
`constants.rs` and rebuild.

The server listens on:
- TCP `0.0.0.0:7200`
- QUIC `0.0.0.0:7201`

For local testing, clients connect via `127.0.0.1`. For remote testing, set
`VM_IP` in `constants.rs` to the server's public IP.

## Running a client

In a new terminal:

```bash
cargo run --bin FinalProject
```

You'll be prompted for a username, then connected to the rendezvous server.

### REPL commands

| Command | Description |
|---|---|
| `list` | Show currently discovered peers |
| `connect <index>` | Dial the peer at index N from `list` |
| `send <message>` | Sign and broadcast a chat message to all peers |
| `quit` | Disconnect and exit cleanly |

Ctrl-C also performs a graceful shutdown.

### How peers connect to each other

When the rendezvous server returns a list of registered peers, each client
automatically dials any new peer it hasn't already connected to. There is no
manual `connect` step — gossipsub forms the message-propagation mesh on top
of these direct libp2p connections without further user input.

## Running multiple clients on one machine

Each client persists its identity in `src/user/identity.key` and
`src/user/libp2p.key` (relative to the working directory). Two clients in the
same working directory will share an identity, which the rendezvous server
treats as a single peer — they won't see each other.

To run multiple clients locally, give each one its own working directory:

```bash
# peer 2
mkdir -p /tmp/peer2/src/user
cd /tmp/peer2
cargo run --manifest-path /IdeaProjects/finalproject-group5_s26/Cargo.toml --bin FinalProject


# peer 3
mkdir -p /tmp/peer3/src/user
cd /tmp/peer3
cargo run --manifest-path /IdeaProjects/finalproject-group5_s26/Cargo.toml --bin FinalProject

```

Each peer's keys will be created fresh under its own `src/user/` on first run.

To verify two peers have distinct identities:

```bash
diff /path/to/repo/src/user/libp2p.key /tmp/peer2/src/user/libp2p.key
```

`diff` should print output (the files differ). If silent, the keys are
identical — delete one set and let the program regenerate them.

## Smoke test

Quick end-to-end verification the system works:

1. Start the server in terminal 1.
2. Start client 1 (`Fran`) in terminal 2 from the repo root.
3. Start client 2 (`bob`) in terminal 3 from `/tmp/peer2`.
4. Wait ~10 seconds. Both clients should print `(discovered 1 peer(s))` and
   `[+] 12D3KooW... joined the chat`.
5. In Fran: `send hello bob`
6. In bob's terminal you should see something like:
   `0xABC...: hello bob`
7. In bob: `send hi fran`
8. Fran's terminal should display the reverse.
9. Ctrl-C bob. Within 30s fran should print `[-] ... left the chat` and
   `(discovered 0 peer(s))`.
10. Restart bob. Fra re-discovers bob and `send` works again.

If all 10 steps pass, the system is healthy.

## Troubleshooting

### `(discovered 0 peer(s))` keeps appearing despite multiple clients running

Two clients are using the same identity. Check the server logs — if you only
see one `Peer registered` line, both clients have the same PeerId. Delete the
`src/user/*.key` files in one of the clients' working directories and restart
that client.

### Sent messages don't reach other peers

The gossipsub mesh hasn't formed yet. Wait until both peers have printed
`[+] <peer> joined the chat` before sending. Mesh formation typically takes
2-5 seconds after subscription.

### `[warn] dropped message — signature mismatch`

The message was tampered with in transit, OR the signing payload format is
inconsistent between clients (e.g. different versions). Make sure all clients
are running the same build.

### `error: failed to download ... feature edition2024 is required`

Your Rust toolchain is too old. Run `rustup default stable` and verify with
`rustc --version` (need 1.85+).

### Up-arrow prints `^[[A` or "unknown command"

Should not happen — escape sequence filter handles this. If it does, your
terminal is sending something exotic; report with the exact characters and
which terminal emulator.

## Architecture overview

- **`src/main.rs`** — Client. Owns the async event loop (`tokio::select!`),
  REPL, swarm orchestration. Single-threaded async, no shared mutable state.
- **`src/stun/main.rs`** — Server. Provides rendezvous and circuit relay so
  clients in different networks can find and reach each other.
- **`src/network/behaviour.rs`** — Defines `ClientBehaviour` (the libp2p
  composite of identify + rendezvous + dcutr + gossipsub).
- **`src/network/gossip.rs`** — Gossipsub helpers: topic, publish, parse.
- **`src/crypto/message.rs`** — `Message` struct with sign/verify methods
  using Ethereum-compatible signatures.
- **`src/user/user.rs`** — Local identity: username + Ethereum signer.
- **`src/constants.rs`** — All tunable constants (timeouts, ports, mesh
  parameters).


## Cloud deployment

The rendezvous server is intended to run on a public-facing GCP instance. To
test against the cloud server instead of localhost:

1. SSH into the GCP VM and run `cargo run --bin stun`.
2. Note the printed `Server PeerId`.
3. On each client machine, edit `src/constants.rs`:
    - Set `VM_IP` to the GCP VM's external IP
    - Set `VM_PEER_ID` to match the server's PeerId
4. Rebuild and run clients normally.