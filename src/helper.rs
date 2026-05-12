use std::collections::HashMap;
use std::error::Error;
use std::fs;

use libp2p::{gossipsub, identify, rendezvous, dcutr, swarm::SwarmEvent, Multiaddr, PeerId};
use tokio::io::AsyncWriteExt;
use tokio::sync::mpsc;
use crate::constants::*;
use crate::network::audio::{self, AudioCall};
use crate::network::chat::{ChatSession};
use crate::network::behaviour::{ClientBehaviour, ClientBehaviourEvent};
use crate::network::chat;
use crate::network::gossip::{parse_inbound};
use crate::user::user::User;


pub enum ConnectionState {
    Disconnected,
    Available,
    Calling(AudioCall),
    Chatting(ChatSession),
}

#[derive(Debug)]
pub enum StateEvent {
    ChatStarted(PeerId, ChatSession),
    ChatEnded(PeerId),
    CallStarted(PeerId, AudioCall),
    CallEnded(PeerId),
}

pub fn load_nicknames() -> HashMap<PeerId, String> {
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

pub async fn print_prompt() -> Result<(), Box<dyn Error>> {
    let mut stdout = tokio::io::stdout();
    stdout.write_all(b"> ").await?;
    stdout.flush().await?;
    Ok(())
}

pub async fn async_println(msg: String) -> Result<(), Box<dyn Error>> {
    let mut stdout = tokio::io::stdout();
    stdout.write_all(b"\r\x1b[2K").await?;
    stdout.write_all((msg + "\n").as_bytes()).await?;
    stdout.flush().await?;
    Ok(())
}

pub async fn handle_user_input(
    input: &str,
    swarm: &mut libp2p::Swarm<ClientBehaviour>,
    peers: &[(PeerId, Multiaddr)],
    nicknames: &mut HashMap<PeerId, String>,
    connection_state: &mut ConnectionState,
    state_tx: &mpsc::Sender<StateEvent>,
    direct_peers: &mut std::collections::HashSet<PeerId>,
) -> Result<bool, Box<dyn Error>> {
    if input.is_empty() {
        return Ok(false);
    }
    if input.starts_with('\x1b') || input.bytes().any(|b| b < 0x20 && b != b'\t') {
        return Ok(false);
    }
    match connection_state {
        ConnectionState::Calling(_) | ConnectionState::Chatting(_) => {
            match input {
                "cmds" => async_println("\ncommands: hangup".to_string()).await?,
                "hangup" => {
                    let prev = std::mem::replace(connection_state, ConnectionState::Available);
                    match prev {
                        ConnectionState::Calling(call) => match call.hangup().await {
                            Ok(_) => async_println("ending call...".to_string()).await?,
                            Err(e) => async_println(format!("hangup error: {}", e)).await?,
                        },
                        ConnectionState::Chatting(chat) => match chat.hangup().await {
                            Ok(_) => async_println("chat session ended".to_string()).await?,
                            Err(e) => async_println(format!("chat session error: {}", e)).await?,
                        },
                        _ => unreachable!(),
                    }
                }
                _ => {
                    if let ConnectionState::Chatting(chat) = connection_state {
                        chat.send_message(input.to_string()).await?;
                    }
                    else{
                        async_println("chat not started".to_string()).await?;
                    }
                }
            }
        }
        ConnectionState::Available => {
            match input {
                "cmds" => async_println("commands: cmds | list | chat <index> | rename <peerId> <name> | call <index> | quit".to_string()).await?,
                "list" => {
                    if peers.is_empty() {
                        async_println("(no peers discovered yet)".to_string()).await?;
                    } else {
                        for (i, (peer_id, addr)) in peers.iter().enumerate() {
                            let name = if let Some(n) = nicknames.get(peer_id) {
                                n.clone()
                            } else {
                                peer_id.to_string()
                            };
                            async_println(format!("  [{}] {} at {}", i, name, addr)).await?;
                        }
                    }
                }
                "quit" => {
                    let contents: String = nicknames
                        .iter()
                        .map(|(peer_id, name)| format!("{} {}\n", peer_id, name))
                        .collect();
                    fs::write("src/user/names.txt", contents)?;
                    return Ok(true);
                }
                cmd if cmd.starts_with("chat ") => {
                    let arg = cmd["chat ".len()..].trim();
                    match arg.parse::<usize>() {
                        Ok(idx) => {
                            if let Some((peer_id, _)) = peers.get(idx) {
                                if !direct_peers.contains(peer_id) {
                                    async_println(format!(
                                        "no direct connection to {} yet: hole-punching in progress, try again in a few seconds",
                                        peer_id
                                    )).await?;
                                    return Ok(false);
                                }
                                let control = swarm.behaviour().stream.new_control();
                                match chat::start_chat(*peer_id, control, state_tx.clone()).await {
                                    Ok(chat) => {
                                        *connection_state = ConnectionState::Chatting(chat);
                                    }
                                    Err(e) => async_println(format!("chat failed {}", e)).await?,
                                }
                                async_println(format!("connecting to {}...", peer_id)).await?;
                            } else {
                                async_println("invalid index".to_string()).await?;
                            }
                        }
                        Err(_) => async_println("usage: chat <number>".to_string()).await?,
                    }
                }
                cmd if cmd.starts_with("rename ") => {
                    let text = cmd["rename ".len()..].trim();
                    if let Some((first, name)) = text.split_once(' ') {
                        let peer_id = first.trim().parse::<PeerId>()?;
                        nicknames.insert(peer_id, name.trim().into());
                    }
                }
                cmd if cmd.starts_with("call ") => {
                    let arg = cmd["call ".len()..].trim();
                    match arg.parse::<usize>() {
                        Ok(idx) => {
                            if let Some((peer_id, _)) = peers.get(idx) {
                                if !direct_peers.contains(peer_id) {
                                    async_println(format!(
                                        "no direct connection to {} yet: hole-punching in progress, try again in a few seconds",
                                        peer_id
                                    )).await?;
                                    return Ok(false);
                                }
                                let control = swarm.behaviour().stream.new_control();
                                match audio::start_call(*peer_id, control, state_tx.clone()).await {
                                    Ok(call) => {
                                        *connection_state = ConnectionState::Calling(call);
                                        async_println(format!("call started with {}", peer_id)).await?;
                                    }
                                    Err(e) => async_println(format!("call failed: {}", e)).await?,
                                }
                            } else {
                                async_println("invalid index".to_string()).await?;
                            }
                        }
                        Err(_) => async_println("usage: call <number>".to_string()).await?,
                    }
                }
                _ => async_println("unknown command".to_string()).await?,
            }
        }
        ConnectionState::Disconnected => {}
    }
    Ok(false)
}

pub async fn handle_swarm_event(
    event: SwarmEvent<ClientBehaviourEvent>,
    swarm: &mut libp2p::Swarm<ClientBehaviour>,
    server_peer_id: PeerId,
    peers: &mut Vec<(PeerId, Multiaddr)>,
    registered: &mut bool,
    connection_state: &mut ConnectionState,
    direct_peers: &mut std::collections::HashSet<PeerId>,
) -> Result<(), Box<dyn Error>> {
    match event {
        SwarmEvent::NewListenAddr { address, .. } => {
            //just log it
            async_println(format!("[net] listening on {}", address)).await?;
        }

        SwarmEvent::Behaviour(ClientBehaviourEvent::Identify(
            identify::Event::Received { info, .. }
        )) => {
            //this is what the rendezvous server sees as our address
            swarm.add_external_address(info.observed_addr.clone());
            if !*registered {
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
        }

        SwarmEvent::ConnectionEstablished { peer_id, endpoint, .. } => {
            // endpoint.get_remote_address() tells you the actual address
            let addr = endpoint.get_remote_address();
            let is_relay = addr.to_string().contains("p2p-circuit");

            if peer_id == server_peer_id {
                async_println("connected to rendezvous server".to_string()).await?;
                async_println("commands: cmds | list | chat <index> | rename <peerId> <name> | call <index> | quit".to_string()).await?;
                *connection_state = ConnectionState::Available;
                print_prompt().await?;
            } else {
                if !is_relay {
                    async_println(format!("[net] direct connection established to {}", peer_id)).await?;
                    direct_peers.insert(peer_id);
                } else {
                    async_println(format!("[net] relay connection to {}", peer_id)).await?;
                }
                print_prompt().await?;
            }
        }

        SwarmEvent::ConnectionClosed { peer_id, .. } => {
            direct_peers.remove(&peer_id);
        }

        SwarmEvent::Behaviour(ClientBehaviourEvent::Rendezvous(
            rendezvous::client::Event::Registered { .. },
        )) => {
            async_println("registered with rendezvous server".to_string()).await?;
            *registered = true;
            //listen for inbound connections via relay
            let relay_addr = format!(
                "/ip4/{}/tcp/{}/p2p/{}/p2p-circuit",
                VM_IP, VM_LISTENING_PORT, VM_PEER_ID
            );
            if let Ok(addr) = relay_addr.parse() {
                let _ = swarm.listen_on(addr);
                async_println("listening for inbound connections via relay".to_string()).await?;
            }
            print_prompt().await?;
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

                let addrs = reg.record.addresses();
                let best_addr = addrs.iter()
                    .find(|a| !a.to_string().contains("p2p-circuit"))
                    .or_else(|| addrs.first());

                if let Some(addr) = best_addr {
                    peers.push((pid, addr.clone()));

                    if !connected.contains(&pid) {
                        for addr in addrs {
                            let _ = swarm.dial(
                                libp2p::swarm::dial_opts::DialOpts::peer_id(pid)
                                    .addresses(vec![addr.clone()])
                                    .build()
                            );
                        }
                    }
                }
            }
        }

        SwarmEvent::Behaviour(ClientBehaviourEvent::Gossipsub(
            gossipsub::Event::Message { message, .. },
        )) => {
            handle_inbound(&message.data).await;
        }

        SwarmEvent::Behaviour(ClientBehaviourEvent::Dcutr(
                                  dcutr::Event { remote_peer_id, result }
                              )) => {
            match result {
                Ok(_) => {
                    async_println(format!(
                        "[dcutr] hole-punch succeeded with {}",
                        remote_peer_id
                    )).await?;
                    direct_peers.insert(remote_peer_id);  // add this
                }
                Err(e) => {
                    async_println(format!(
                        "[dcutr] hole-punch FAILED with {}: {} - relay connection still active",
                        remote_peer_id, e
                    )).await?;
                }
            }
        }

        _ => {}
    }
    Ok(())
}

async fn handle_inbound(data: &[u8]) {
    match parse_inbound(data) {
        Ok(msg) => match msg.verify() {
            Ok(true) => {
                let _ = async_println(format!("{}: {}", msg.addr, msg.payload).to_string()).await;
            }
            Ok(false) => {
                let _ = async_println("[warn] dropped message — signature mismatch".to_string()).await;
            }
            Err(e) => {
                let _ = async_println(format!("[warn] verification error: {}", e).to_string()).await;
            }
        },
        Err(e) => {
            let _ = async_println(format!("[warn] malformed message: {}", e)).await;
        }
    }
}
