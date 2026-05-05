use std::collections::HashMap;
use std::error::Error;
use std::fs;
use std::fs::File;
use std::io::BufWriter;
use std::str::FromStr;
use std::time::Duration;

use alloy_signer_local::PrivateKeySigner;
use libp2p::{
    dcutr,
    futures::StreamExt,
    gossipsub,
    identify,
    identity::Keypair,
    noise, rendezvous,
    swarm::SwarmEvent,
    tcp, yamux, Multiaddr, PeerId, SwarmBuilder,
    StreamProtocol,
};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::time;

mod constants;
mod crypto;
mod network;
mod user;
mod util;

use constants::*;
use network::behaviour::{build_gossipsub, ClientBehaviour, ClientBehaviourEvent};
use network::gossip::{chat_topic, parse_inbound, publish};
use user::user::User;

use libp2p_stream as stream;
use crate::network::audio::{self, AudioCall};

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    // load or generate secp256k1 signing key (Ethereum identity)
    let signer = if fs::exists(IDENTITY)? {
        let bytes = fs::read(IDENTITY)?;
        let arr: [u8; 32] = bytes
            .try_into()
            .map_err(|_| "identity.key: incorrect length, expected 32 bytes")?;
        PrivateKeySigner::from_bytes(&arr.into())?
    } else {
        let signer = PrivateKeySigner::random();
        fs::write(IDENTITY, signer.credential().to_bytes())?;
        signer
    };

    let libp2p_keypair = if fs::exists(LIBP2P_IDENTITY)? {
        let bytes = fs::read(LIBP2P_IDENTITY)?;
        Keypair::from_protobuf_encoding(&bytes)?
    } else {
        let kp = Keypair::generate_ed25519();
        fs::write(LIBP2P_IDENTITY, kp.to_protobuf_encoding()?)?;
        kp
    };

    // prompt for username (async, non-blocking)
    let username = prompt_username().await?;
    println!("username: {}", username);

    // we own the User now, not _user — the `send` command needs to call sign_message
    let mut user = User::create_user(username.clone(), signer.clone());

    let mut swarm = SwarmBuilder::with_existing_identity(libp2p_keypair.clone())
        .with_tokio()
        .with_quic()
        .with_dns()?
        .with_behaviour(|kp| ClientBehaviour {
            identify: identify::Behaviour::new(
                identify::Config::new("/chat/1.0.0".to_string(), kp.public())
                    .with_agent_version(username.clone()),
            ),
            rendezvous: rendezvous::client::Behaviour::new(kp.clone()),
            dcutr: dcutr::Behaviour::new(kp.public().to_peer_id()),
            gossipsub: build_gossipsub(),
            stream: stream::Behaviour::new(),
        })?
        .with_swarm_config(|cfg| {
            cfg.with_idle_connection_timeout(Duration::from_secs(IDLE_TIMEOUT_SECS))
        })
        .build();

    swarm.listen_on(LISTEN_ADDR.parse()?)?;

    // subscribe to the chat topic so gossipsub will deliver messages on it
    swarm.behaviour_mut().gossipsub.subscribe(&chat_topic())?;

    // dial the rendezvous/STUN server
    let server_addr: Multiaddr =
        format!("/ip4/{}/udp/{}/quic-v1", VM_IP, VM_LISTENING_PORT).parse()?;
    let server_peer_id = PeerId::from_str(VM_PEER_ID)
        .map_err(|_| "VM_PEER_ID in constants.rs is not a valid PeerId")?;
    swarm.dial(server_addr)?;
    let mut incoming_calls = swarm
        .behaviour()
        .stream
        .new_control()
        .accept(StreamProtocol::new(AUDIO_PROTOCOL))?;

    tokio::spawn(async move {
        while let Some((peer_id, stream)) = incoming_calls.next().await {
            tokio::spawn(audio::handle_inbound_call(stream, peer_id));
        }
    });
    println!("connecting to rendezvous server...");

    // application state: discovered peers + registration status
    let mut peers: Vec<(PeerId, Multiaddr)> = Vec::new();
    let mut registered = false;
    let mut active_call: Option<AudioCall> = None;
    let mut nicknames: HashMap<PeerId, String> = load_nicknames();

    //seeds nicknames


    // async I/O sources for the select! loop
    let mut stdin = BufReader::new(tokio::io::stdin()).lines();
    let mut discover_tick = time::interval(Duration::from_secs(DISCOVERY_INTERVAL_SECS));
    discover_tick.tick().await; // discard the immediate first tick


    // main concurrent event loop
    loop {
        tokio::select! {
            // user typed a line into the terminal
            maybe_line = stdin.next_line() => {
                match maybe_line? {
                    Some(line) => {
                        if handle_user_input(line.trim(), &mut swarm, &mut user, &peers, &mut active_call, &mut nicknames).await? {
                            break;
                        }
                        print_prompt().await?;
                    }
                    None => break,
                }
            }

            // swarm produced an event (connection, discovery, gossipsub message, etc.)
            event = swarm.select_next_some() => {
                handle_swarm_event(
                    event,
                    &mut swarm,
                    server_peer_id,
                    &mut peers,
                    &mut registered,
                ).await?;
            }

            // periodic re-discovery so peers who join after us still appear
            _ = discover_tick.tick() => {
                if registered {
                    swarm.behaviour_mut().rendezvous.discover(
                        Some(rendezvous::Namespace::from_static(CHAT_NAMESPACE)),
                        None,
                        None,
                        server_peer_id,
                    );
                }
            }

            // graceful shutdown
            _ = tokio::signal::ctrl_c() => {
                async_println("shutting down").await?;
                break;
            }
        }
    }

    Ok(())
}

fn load_nicknames() -> HashMap<PeerId, String> {
    let Ok(contents) = fs::read_to_string("src/user/names.txt") else {
        return HashMap::new();
    };
    contents
        .lines()
        .filter_map(|line| {
            let (peer_id_str, name) = line.split_once(' ')?;
            let peer_id = peer_id_str.parse::<PeerId>().ok()?;
            Some((peer_id, name.to_string()))
        })
        .collect()
}

// helper functions
async fn prompt_username() -> Result<String, Box<dyn Error>> {
    let mut stdout = tokio::io::stdout();
    stdout.write_all(b"please enter your name: ").await?;
    stdout.flush().await?;

    let mut stdin = BufReader::new(tokio::io::stdin());
    let mut username = String::new();
    loop {
        username.clear();
        let n = stdin.read_line(&mut username).await?;
        if n == 0 {
            return Err("stdin closed before username entered".into());
        }
        let trimmed = username.trim();
        if !trimmed.is_empty() {
            return Ok(trimmed.to_string());
        }
        stdout.write_all(b"username cannot be empty: ").await?;
        stdout.flush().await?;
    }
}

async fn print_prompt() -> Result<(), Box<dyn Error>> {
    let mut stdout = tokio::io::stdout();
    stdout.write_all(b"> ").await?;
    stdout.flush().await?;
    Ok(())
}

async fn async_println(msg: &str) -> Result<(), Box<dyn Error>> {
    let mut stdout = tokio::io::stdout();
    stdout.write_all(b"\r\x1b[2K").await?;
    stdout.write_all(msg.as_bytes()).await?;
    stdout.write_all(b"\n> ").await?;
    stdout.flush().await?;
    Ok(())
}

/// Parses one line of REPL input and acts on it. Returns Ok(true) on quit.
/// Now async because `send` calls user.sign_message().await.
async fn handle_user_input(
    input: &str,
    swarm: &mut libp2p::Swarm<ClientBehaviour>,
    user: &mut User,
    peers: &[(PeerId, Multiaddr)],
    active_call: &mut Option<AudioCall>,
    nicknames: &mut HashMap<PeerId, String>,
) -> Result<bool, Box<dyn Error>> {
    if input.is_empty() {
        return Ok(false);
    }
    if input.starts_with('\x1b') || input.bytes().any(|b| b < 0x20 && b != b'\t') {
        return Ok(false);
    }

    match input {
        "cmds" => {println!("\ncommands: cmds | list | connect <index> | rename <peerId> <name> | call <index> | hangup | send <message> | quit")}
        "list" => {
            if peers.is_empty() {
                println!("(no peers discovered yet)");
            } else {
                for (i, (peer_id, addr)) in peers.iter().enumerate() {
                    let mut name = peer_id.to_string();
                    if nicknames.contains_key(peer_id) {
                        name = nicknames[peer_id].clone();
                    }

                    println!("  [{}] {} at {}", i, name, addr);
                }
            }
        }
        "quit" => {
            let contents: String = nicknames.iter()
                .map(|(peer_id, name)| format!("{} {}\n", peer_id, name))
                .collect();
            fs::write("src/user/names.txt", contents)?;
            return Ok(true)
        }
        cmd if cmd.starts_with("connect ") => {
            let arg = cmd["connect ".len()..].trim();
            let idx: usize = match arg.parse() {
                Ok(n) => n,
                Err(_) => {
                    println!("usage: connect <number>");
                    return Ok(false);
                }
            };
            if let Some((peer_id, addr)) = peers.get(idx) {
                println!("connecting to {}...", peer_id);
                swarm.dial(addr.clone())?;
                // TODO: cryptographer's handshake fires when ConnectionEstablished
                //       arrives in handle_swarm_event below
            } else {
                println!("invalid index");
            }
        }

        cmd if cmd.starts_with("rename ") => {
            let text = cmd["rename ".len()..].trim();
            if let Some((first, name)) = text.split_once(' ') {
                let peerId = first.trim().parse::<PeerId>()?;
               nicknames.insert(peerId, name.trim().into());
            }
        }

        cmd if cmd.starts_with("send ") => {
            let body = cmd["send ".len()..].trim().to_string();
            if body.is_empty() {
                println!("usage: send <message>");
                return Ok(false);
            }
            let signed = user.sign_message(body).await?;
            match publish(&mut swarm.behaviour_mut().gossipsub, &signed) {
                Ok(id) => println!("sent (id: {:?})", id),
                Err(e) => println!("send error: {}", e),
            }
        }
        cmd if cmd.starts_with("call ") => {
            if active_call.is_some() {
                println!("already in a call");
                return Ok(false);
            }
            let arg = cmd["call ".len()..].trim();
            let idx: usize = match arg.parse() {
                Ok(n) => n,
                Err(_) => {
                    println!("usage: call <number>");
                    return Ok(false);
                }
            };
            if let Some((peer_id, _)) = peers.get(idx) {
                let control = swarm.behaviour().stream.new_control();
                match audio::start_call(*peer_id, control).await {
                    Ok(call) => {
                        *active_call = Some(call);
                        println!("call started with {}", peer_id);
                        // store call handle somewhere to hang up later
                    }
                    Err(e) => println!("call failed: {}", e),
                }
            } else {
                println!("invalid index");
            }
        }
        "hangup" => {
            match active_call.take() {
                Some(call) => {
                    match call.hangup().await {
                        Ok(_) => println!("call ended"),
                        Err(e) => println!("hangup error: {}", e),
                    }
                }
                None => println!("no active call"),
            }
        }
        _ => println!("unknown command"),
    }
    Ok(false)
}

async fn handle_swarm_event(
    event: SwarmEvent<ClientBehaviourEvent>,
    swarm: &mut libp2p::Swarm<ClientBehaviour>,
    server_peer_id: PeerId,
    peers: &mut Vec<(PeerId, Multiaddr)>,
    registered: &mut bool,
) -> Result<(), Box<dyn Error>> {
    match event {
        SwarmEvent::NewListenAddr { address, .. } => {
            swarm.add_external_address(address);
        }

        SwarmEvent::ConnectionEstablished { peer_id, .. } if peer_id == server_peer_id => {
            async_println("connected to rendezvous server").await?;
            println!("\ncommands: cmds | list | connect <index> | rename <peerId> <name> | call <index> | hangup | send <message> | quit");
            print_prompt().await?;
            swarm.behaviour_mut().rendezvous.register(
                rendezvous::Namespace::from_static(CHAT_NAMESPACE),
                server_peer_id,
                None,
            )?;
            swarm.behaviour_mut().rendezvous.discover(
                Some(rendezvous::Namespace::from_static(CHAT_NAMESPACE)),
                None,
                None,
                server_peer_id,
            );
        }

        SwarmEvent::ConnectionEstablished { peer_id, .. } => {
            async_println(&format!("peer connected: {}", peer_id)).await?;
            // TODO: cryptographer kicks off Hello handshake here
        }

        SwarmEvent::ConnectionClosed { peer_id, .. } => {
            async_println(&format!("peer disconnected: {}", peer_id)).await?;
        }

        SwarmEvent::Behaviour(ClientBehaviourEvent::Rendezvous(
                                  rendezvous::client::Event::Registered { .. },
                              )) => {
            async_println("registered with rendezvous server").await?;
            *registered = true;
        }

        SwarmEvent::Behaviour(ClientBehaviourEvent::Rendezvous(
                                  rendezvous::client::Event::Discovered { registrations, .. },
                              )) => {
            let local = *swarm.local_peer_id();
            let connected: std::collections::HashSet<PeerId> =
                swarm.connected_peers().copied().collect();

            peers.clear();
            for reg in registrations {
                let pid = reg.record.peer_id();
                if pid == local {
                    continue;
                }
                if let Some(addr) = reg.record.addresses().first() {
                    peers.push((pid, addr.clone()));

                    // Auto-dial peers we discover but aren't connected to yet.
                    // This is what bootstraps the gossipsub mesh. Needed for exchanging subscriptions
                    if !connected.contains(&pid) {
                        if let Err(e) = swarm.dial(addr.clone()) {
                            async_println(&format!(
                                "(failed to auto-dial {}: {})", pid, e
                            )).await?;
                        }
                    }
                }
            }
            async_println(&format!("(discovered {} peer(s))", peers.len())).await?;
        }

        //gossipsub events
        SwarmEvent::Behaviour(ClientBehaviourEvent::Gossipsub(
                                  gossipsub::Event::Subscribed { peer_id, .. },
                              )) => {
            async_println(&format!("[+] {} joined the chat", peer_id)).await?;
        }

        SwarmEvent::Behaviour(ClientBehaviourEvent::Gossipsub(
                                  gossipsub::Event::Unsubscribed { peer_id, .. },
                              )) => {
            async_println(&format!("[-] {} left the chat", peer_id)).await?;
        }

        SwarmEvent::Behaviour(ClientBehaviourEvent::Gossipsub(
                                  gossipsub::Event::Message { message, .. },
                              )) => {
            handle_inbound(&message.data).await;
        }

        _ => {}
    }
    Ok(())
}

/// Deserializes, verifies, and prints an inbound gossipsub message.
async fn handle_inbound(data: &[u8]) {
    match parse_inbound(data) {
        Ok(msg) => match msg.verify() {
            Ok(true) => {
                let _ = async_println(&format!("{}: {}", msg.addr, msg.payload)).await;
            }
            Ok(false) => {
                let _ = async_println("[warn] dropped message — signature mismatch").await;
            }
            Err(e) => {
                let _ = async_println(&format!("[warn] verification error: {}", e)).await;
            }
        },
        Err(e) => {
            let _ = async_println(&format!("[warn] malformed message: {}", e)).await;
        }
    }
}