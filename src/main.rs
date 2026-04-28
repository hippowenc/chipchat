use std::error::Error;
use std::fs;
use std::str::FromStr;
use std::time::Duration;

use alloy_signer_local::PrivateKeySigner;
use libp2p::{
    dcutr,
    futures::StreamExt,
    identify,
    identity::Keypair,
    noise, rendezvous,
    swarm::{NetworkBehaviour, SwarmEvent},
    tcp, yamux, Multiaddr, PeerId, SwarmBuilder,
};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::time;

mod constants;
mod crypto;
mod network;
mod user;
mod util;

use constants::*;
use user::user::User;

#[derive(NetworkBehaviour)]
struct ClientBehaviour {
    identify: identify::Behaviour,
    rendezvous: rendezvous::client::Behaviour,
    dcutr: dcutr::Behaviour,
}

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

    // load or generate Ed25519 libp2p keypair (transport identity)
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
    let _user = User::create_user(username.clone(), signer.clone());

    // build the libp2p swarm
    let mut swarm = SwarmBuilder::with_existing_identity(libp2p_keypair.clone())
        .with_tokio()
        .with_tcp(
            tcp::Config::default().nodelay(true),
            noise::Config::new,
            || yamux::Config::default(),
        )?
        .with_quic()
        .with_dns()?
        .with_behaviour(|kp| ClientBehaviour {
            identify: identify::Behaviour::new(
                identify::Config::new("/chat/1.0.0".to_string(), kp.public())
                    .with_agent_version(username.clone()),
            ),
            rendezvous: rendezvous::client::Behaviour::new(kp.clone()),
            dcutr: dcutr::Behaviour::new(kp.public().to_peer_id()),
        })?
        .with_swarm_config(|cfg| {
            cfg.with_idle_connection_timeout(Duration::from_secs(IDLE_TIMEOUT_SECS))
        })
        .build();

    swarm.listen_on(LISTEN_ADDR.parse()?)?;

    // dial the rendezvous/STUN server
    let server_addr: Multiaddr =
        format!("/ip4/{}/tcp/{}", VM_IP, VM_LISTENING_PORT).parse()?;
    let server_peer_id = PeerId::from_str(VM_PEER_ID)
        .map_err(|_| "VM_PEER_ID in constants.rs is not a valid PeerId")?;
    swarm.dial(server_addr)?;
    println!("connecting to rendezvous server...");

    // application state: discovered peers + registration status
    let mut peers: Vec<(PeerId, Multiaddr)> = Vec::new();
    let mut registered = false;

    // async I/O sources for the select! loop
    let mut stdin = BufReader::new(tokio::io::stdin()).lines();
    let mut discover_tick = time::interval(Duration::from_secs(DISCOVERY_INTERVAL_SECS));
    discover_tick.tick().await; // discard the immediate first tick

    println!("\ncommands: list | connect <index> | quit");
    print_prompt().await?;

    // main concurrent event loop
    // Each arm of select! is an independent input source; none blocks the
    // others. This is the core of the System Integrator's role.
    loop {
        tokio::select! {
            // user typed a line into the terminal
            maybe_line = stdin.next_line() => {
                match maybe_line? {
                    Some(line) => {
                        if handle_user_input(line.trim(), &mut swarm, &peers)? {
                            break; // user typed "quit"
                        }
                        print_prompt().await?;
                    }
                    None => break, // stdin closed
                }
            }

            // swarm produced an event (connection, discovery, etc.)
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

// helper functions
/// Prompts for a username asynchronously. Re-prompts if the user enters a blank
/// line. Returns an error only if stdin closes unexpectedly.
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

/// Writes the REPL prompt without a trailing newline so the cursor stays on
/// the same line.
async fn print_prompt() -> Result<(), Box<dyn Error>> {
    let mut stdout = tokio::io::stdout();
    stdout.write_all(b"> ").await?;
    stdout.flush().await?;
    Ok(())
}

/// Prints a message from a background task without trampling the user's
/// in-progress input. Carriage-return + clear-line, message, redraw prompt.
async fn async_println(msg: &str) -> Result<(), Box<dyn Error>> {
    let mut stdout = tokio::io::stdout();
    // \r returns to column 0; \x1b[2K clears the entire line
    stdout.write_all(b"\r\x1b[2K").await?;
    stdout.write_all(msg.as_bytes()).await?;
    stdout.write_all(b"\n> ").await?;
    stdout.flush().await?;
    Ok(())
}

/// Parses one line of REPL input and acts on it. Returns Ok(true) if the user
/// asked to quit, Ok(false) otherwise.
fn handle_user_input(
    input: &str,
    swarm: &mut libp2p::Swarm<ClientBehaviour>,
    peers: &[(PeerId, Multiaddr)],
) -> Result<bool, Box<dyn Error>> {
    if input.is_empty() {
        return Ok(false);
    }

    // Ignore stray escape sequences (arrow keys, etc.) so they don't show up
    // as "unknown command".
    if input.starts_with('\x1b')
        || input.bytes().any(|b| b < 0x20 && b != b'\t')
    {
        return Ok(false);
    }

    match input {
        "list" => {
            if peers.is_empty() {
                println!("(no peers discovered yet)");
            } else {
                for (i, (peer_id, addr)) in peers.iter().enumerate() {
                    println!("  [{}] {} at {}", i, peer_id, addr);
                }
            }
        }
        "quit" => return Ok(true),
        cmd if cmd.starts_with("connect ") => {
            let idx: usize = cmd["connect ".len()..].trim().parse()?;
            if let Some((peer_id, addr)) = peers.get(idx) {
                println!("connecting to {}...", peer_id);
                swarm.dial(addr.clone())?;
                // TODO: cryptographer's handshake fires when ConnectionEstablished
                //       arrives in handle_swarm_event below
            } else {
                println!("invalid index");
            }
        }
        _ => println!("unknown command"),
    }
    Ok(false)
}

/// Routes a single swarm event to the right handler. Mutates peer list and the
/// `registered` flag as a side effect. Async because it uses async_println to
/// avoid trampling the user's input line.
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

        // Connected to the rendezvous server: register + discover.
        SwarmEvent::ConnectionEstablished { peer_id, .. } if peer_id == server_peer_id => {
            async_println("connected to rendezvous server").await?;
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

        // Connected to a peer (we dialed them or they dialed us). The
        // cryptographer's handshake protocol will go here.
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
            // Replace the peer list each discovery cycle so departures are
            // reflected, not just arrivals.
            let local = *swarm.local_peer_id();
            peers.clear();
            for reg in registrations {
                let pid = reg.record.peer_id();
                if pid == local {
                    continue;
                }
                if let Some(addr) = reg.record.addresses().first() {
                    peers.push((pid, addr.clone()));
                }
            }
            async_println(&format!("(discovered {} peer(s))", peers.len())).await?;
        }

        _ => {}
    }
    Ok(())
}
