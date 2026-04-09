1. The Node Architect (Engineer 1)
Detail: This role is responsible for the "Handshake and Discovery" layer. They work primarily with rust-libp2p transports (TCP/QUIC) and the Kademlia DHT. They must solve the problem of how a node in Waco, Texas, finds a peer in a different network without a central server.

Why it's important: This is the physical foundation. If the Node Architect fails, the application is just a local chat script. They handle NAT traversal and peer discovery, which are the most common "silent killers" of P2P projects. Their success ensures that the network is reachable and resilient.

2. The Network Router (Engineer 2)
Detail: While Engineer 1 finds the peers, Engineer 2 decides how to talk to them. They implement the Gossipsub protocol. Their job is to manage the "Pub/Sub" logic—ensuring that when a message is sent, it propagates efficiently through the mesh without causing a broadcast storm (where the same message loops infinitely).

Why it's important: P2P networks are inherently noisy. Without a dedicated Router role, the network will either drop messages or consume 100% of the user's bandwidth with redundant data. They provide the reliable "delivery service" that the rest of the application relies on.

3. The Cryptographer (Engineer 3)
Detail: This role owns the Identity layer using ethers-rs. They manage the local wallet, the generation of cryptographic signatures for every outbound message, and the verification of signatures on inbound messages. They must ensure that the "Sender" field in a message cannot be spoofed.

Why it's important: In a decentralized network, there is no "Admin" to verify users. Trust must be mathematical. This role is the only thing preventing a malicious actor from joining your mesh and impersonating other users. They turn a "chat room" into a "secure communication protocol."

4. The System Integrator (Engineer 4)
Detail: This is the most difficult role because they own the Async Event Loop. They use Tokio to orchestrate the other three modules. They manage the tokio::select! block that simultaneously listens for user keyboard input, incoming libp2p network events, and internal cryptographic verification results.

Why it's important: Rust’s async runtime is powerful but brittle. If the Integrator doesn't manage lifetimes and thread-safety correctly, the app will deadlock or panic. They ensure that the UI stays responsive while the background network tasks are churning. They are the "glue" that prevents the project from being four disconnected libraries.
