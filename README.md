[![Review Assignment Due Date](https://classroom.github.com/assets/deadline-readme-button-22041afd0340ce965d47ae6ef1cefeee28c7c493a6346c4f15d667ab976d596c.svg)](https://classroom.github.com/a/mun0VlAh)
Goal: Apply the knowledge you've learned in new ways.

# Project description
This is an open-ended project. Students can extend their BearTV project or do something new from the ground up. Project ideas must be approved by Dr. Freeman.

You must give a **formal presentation** of your project in place of a final exam. Each group will have ~12 minutes to present their work. Each member of the group must speak. You should have slides. Your presentation must include a demo of your project, although it may invlude a pre-recorded screen capture. In your presentation, you should introduce the problem that you addressed, how you addressed it, technical challenges you faced, what you learned, and next steps (if you were to continue developing it).

You may use AI LLM tools to assist with the development of your project, including code assistant tools like GitHub Copilot. If you do use any AI tools, you must describe your use during your presentation.

Unless you get specific approval otherwise, your project **must** include some component deployed on a cloud hosting service. You can use AWS, GCP, Azure, etc. These services have free tiers, and you might consider looking into tiers specifically for students.

**Graudate students enrolled in CSI-5321:** You have additional requirements. See the bottom of the README.

## Milestones
- You must present your project idea to Dr. Freeman within the first week to get it approved
- You must meet with Dr. Freeman within the first 3 weeks to give a status update and discuss roadblocks
- See the course schedule spreadhseet for specific dates

## Project Ideas
- Simulate UDP packet loss and packet corruption in BearTV in a non-deterministic way (i.e., don't just drop every Nth packet). Then, extend the application protocol to be able to detect and handle this packet loss.
- Extend the BearTV protocol to support streaming images (or video!) alongside the CC data, and visually display them on the client. This should be done in such a way that it is safely deliver*able* over *any* implementation of IPv4. The images don't have to be relevant to the caption data--you can get them randomly on the server from some image source.
- Do something hands on with a video streaming protocol such as MoQ, DASH, or HLS.
- Implement QUIC
- Develop a new congestion control algorithm and evaluate it compared to existing algorithms in a realistic setting
- Make significant contributions to a relevant open-source repository (e.g., moq-rs)
- Implement a VPN
- Implement a DNS
- Do something with route optimization
- Implement an HTTP protocol and have a simple website demo

--> These are just examples. I hope that you'll come up with a better idea to suit your own interests!

## Libraries

Depending on the project, there may be helpful libraries you find to help you out. However, there may also be libraries that do all the interesting work for you. Depending on the project, you'll need to determine what should be fair game. For example, if your project is to implement HTTP, then you shouldn't leverage an HTTP library that does it for you.

If you're unsure if a library is okay to use, just ask me.

## Languages

The core of your project should, ideally, be written in Rust. Depending on the project idea, however, I'm open to allowing the use of other languages if there's a good reason for it. For me to approve such a request, the use of a different language should enable greater learning opportunities for your group.

# Submission

## Questions

**What is your project?**

We built a fully decentralized peer-to-peer communication application in Rust. It allows any two users on completely separate networks to discover each other, exchange cryptographically signed broadcast messages, start private one-on-one text chat sessions, and make live peer-to-peer voice calls. The only centralized component is a lightweight rendezvous/relay server we deployed on Google Cloud Platform; once two peers have found each other, all communication flows directly between them with no server in the middle.

**What novel work did you do?**

- NAT traversal pipeline: We composed libp2p's identify protocol, Direct Connection Upgrade through Relay, and circuit relay into a transparent two-phase NAT traversal system. The identify protocol tells each node its own external address; then attempts UDP hole-punching; if that fails, traffic falls back through the GCP relay.
- Ethereum-based message authentication: Every gossipsub broadcast is signed with the sender's Ethereum private key (via the alloy crate) and verified on receipt. This is application-layer trust with no central authority (makes it to where you cannot spoof another user's identity due to not having their private key).
- Custom audio framing protocol: We designed our own binary wire format for audio over libp2p-stream, including sequence numbers and a jitter buffer to handle out-of-order delivery and smooth playback without a media server.
- Async REPL alongside a live event loop: The terminal interface runs inside the same `tokio::select!` loop as the network swarm and audio streams, keeping the UI responsive without a separate thread or blocking the event loop.

**What did you learn?**

- How NAT traversal actually works in practice: the identify protocol is the prerequisite for hole-punching because you need to know your external address before you can advertise it, and QUIC circuit relay is not supported. How gossipsub forms a mesh and why content-based message deduplication is necessary to prevent the same message from looping through the network indefinitely. The Tokio async model in depth, managing multiple concurrent event sources (keyboard, network swarm, audio capture, audio playback, hangup signals) without deadlocks or starvation using `mpsc` channels and `tokio::select!`.
- Ethereum's signing and recovery model and how it can provide identity guarantees entirely outside of a blockchain context. How libp2p's layered `NetworkBehaviour` macro composes multiple independent protocols (identify, rendezvous, relay, dcutr, gossipsub, stream) into a single swarm driver.

**What was challenging?**

- NAT traversal timing: The rendezvous registration had to be deferred until after the identify protocol returned our external address. Registering too early meant we advertised a loopback address, so other peers could find us but never connect.
- Circuit relay over TCP: Circuit relay in libp2p only works over TCP, not QUIC. We initially had only a QUIC transport and were confused why relay connections never formed. Adding an explicit TCP transport and listen address on both the client and server fixed it.
- Audio call hanging on relay connections: Opening a libp2p-stream to a peer connected only through the relay caused the call to hang silently. We fixed this by gating `call` and `chat` commands on the `direct_peers` set. Streams are only opened once dcutr has confirmed a direct connection.
- Audio sample rate negotiation: Different machines report different native sample rates. We had to query the device's supported config ranges and find one that matched our target rate, falling back to the device default, to avoid distorted playback.
- Gossipsub mesh formation: With only two peers, the mesh parameters need careful tuning (`mesh_n`, `mesh_n_low`, `mesh_n_high`, `mesh_outbound_min`) to avoid both nodes refusing to form a mesh because neither has enough peers.

**What AI tools did you use, and what did you use them for? What were their benefits and drawbacks?**

We used a mix between Claude, ChatGPT and Co-Pilot for a range of tasks. Most of the time we used it for debugging and troubleshooting issues that we were running into. It was also good for drafting step-by-step plans that we could use as a group to know what needed to be implemented or fixed next. We also used these tools to do a lot of the busy work such as summarizing key project ideas or giving us ideas for what to talk about for our presentation. One downside is that AI in general likes to hallucinate and doesn't always give you the right information when needed.

**What would you do differently next time?**

Start NAT traversal testing between real separate networks much earlier. Most of our local testing worked fine, and the NAT issues only surfaced late because we were testing on the same machine or LAN. Use a structured logging library (like `tracing`) from day one instead of ad-hoc `println!` calls — debugging async race conditions with plain print statements is painful. Add an Opus codec for audio compression; streaming raw PCM at 48 kHz works but consumes far more bandwidth than necessary, and a codec would make calls viable over constrained connections. Design the peer list data structure as an event-driven map from the start rather than a `Vec` that gets cleared and rebuilt on every discovery cycle. Also in general just locking in a little earlier — some of our group members had other responsibilities, but starting and working on the project earlier would have saved a lot of time and stress.

## What to submit
- Push your working code to the main branch of your team's GitHub Repository before the deadline
- Edit the README to answer the above questions
- On Teams, *each* member of the group must individually upload answers to these questions:
	- What did you (as an individual) contribute to this project?
	- What did the other members of your team contribute?
	- Do you have any concerns about your own performance or that of your team members? Any comments will remain confidential, and Dr. Freeman will try to address them in a way that preserves anonymity.
	- What feedback do you have about this course?

## Grading

Grading will be based on...
- The technical merit of the group's project
- The contribution of each individual group member
- Evidence of consistent work, as revealed during milestone meetings
- The quality of the final presentation

# 5321 Extra requirements

(For graudate students enrolled in CSI-5321)

Your project **must** have a research component to it. That is, you must set out to address an open research question using some networking concepts you've learned in this course. Subject to my approval, this project can be an extension of a project you're currently working on with your advisor.

Along with your code repository and presentation, you must submit a 4+ page paper (plus biblography), in double-column paper using the [ACM LaTeX template](https://www.acm.org/publications/proceedings-template) under the `sigconf` document class. This paper should include a brief introduction, related work, a description of your approach, experimental results, and a conclusion. Your goal should be to have a paper of high enough quality that it can be easily extended for a full submission to a research conference.

All other instructions for the project apply, including the above submission questions.

## 5321 Research ideas

- Investigate the efficacy of congestion control algorithms for QUIC. Design your own improvements for some application, and evaluate it.
- Propose improvements to, or novel applications of, the Media Over QUIC protocol
- Limitations of QUIC IP switching
- Quality adaptation for lossy data streaming of something other than traditional video
- Distributed databases, federation, or blockchain
- Protocol security flaws
- IoT, WiFi 8, or 6G
- CDN performance (e.g., content steering)
- Live video streaming with distributed super-resolution between server/client for higher quality and lower latency
- Mesh networking
- Machine learning for routing protocols

--> These are just examples. I hope that you'll come up with a better idea to suit your own interests!
