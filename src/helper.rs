use std::collections::HashMap;
use std::error::Error;
use std::fs;

use libp2p::{gossipsub, rendezvous, swarm::SwarmEvent, Multiaddr, PeerId};
use tokio::io::AsyncWriteExt;
use crate::constants::*;
use crate::network::audio::{self, AudioCall};
use crate::network::behaviour::{ClientBehaviour, ClientBehaviourEvent};
use crate::network::gossip::{parse_inbound, publish};
use crate::user::user::User;


pub enum ConnectionState{
    Disconnected,
    Available,
    Calling,
    Chatting,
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

pub async fn async_println(msg: &str) -> Result<(), Box<dyn Error>> {
    let mut stdout = tokio::io::stdout();
    stdout.write_all(b"\r\x1b[2K").await?;
    stdout.write_all(msg.as_bytes()).await?;
    stdout.write_all(b"\n> ").await?;
    stdout.flush().await?;
    Ok(())
}

pub async fn handle_user_input(
    input: &str,
    swarm: &mut libp2p::Swarm<ClientBehaviour>,
    user: &mut User,
    peers: &[(PeerId, Multiaddr)],
    active_call: &mut Option<AudioCall>,
    nicknames: &mut HashMap<PeerId, String>,
    connection_state: &mut ConnectionState
) -> Result<bool, Box<dyn Error>> {
    if input.is_empty() {
        return Ok(false);
    }
    if input.starts_with('\x1b') || input.bytes().any(|b| b < 0x20 && b != b'\t') {
        return Ok(false);
    }

    match input {
        "cmds" => println!("\ncommands: cmds | list | connect <index> | rename <peerId> <name> | call <index> | hangup | send <message> | quit"),
        "list" => {
            if peers.is_empty() {
                println!("(no peers discovered yet)");
            } else {
                for (i, (peer_id, addr)) in peers.iter().enumerate() {
                    let name = if let Some(n) = nicknames.get(peer_id) {
                        n.clone()
                    } else {
                        peer_id.to_string()
                    };
                    println!("  [{}] {} at {}", i, name, addr);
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
        cmd if cmd.starts_with("connect ") => {
            let arg = cmd["connect ".len()..].trim();
            match arg.parse::<usize>() {
                Ok(idx) => {
                    if let Some((peer_id, addr)) = peers.get(idx) {

                        println!("connecting to {}...", peer_id);
                        swarm.dial(addr.clone())?;
                        *connection_state = ConnectionState::Chatting;
                    } else {
                        println!("invalid index");
                    }
                }
                Err(_) => println!("usage: connect <number>"),
            }
        }
        cmd if cmd.starts_with("rename ") => {
            let text = cmd["rename ".len()..].trim();
            if let Some((first, name)) = text.split_once(' ') {
                let peer_id = first.trim().parse::<PeerId>()?;
                nicknames.insert(peer_id, name.trim().into());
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
            match arg.parse::<usize>() {
                Ok(idx) => {
                    if let Some((peer_id, _)) = peers.get(idx) {
                        let control = swarm.behaviour().stream.new_control();
                        match audio::start_call(*peer_id, control).await {
                            Ok(call) => {
                                *active_call = Some(call);
                                *connection_state = ConnectionState::Calling;
                                println!("call started with {}", peer_id);
                            }
                            Err(e) => println!("call failed: {}", e),
                        }
                    } else {
                        println!("invalid index");
                    }
                }
                Err(_) => println!("usage: call <number>"),
            }
        }
        "hangup" => match connection_state {
            ConnectionState::Calling => match active_call.take() {
                Some(call) => match call.hangup().await {
                    Ok(_) => { *connection_state = ConnectionState::Available; println!("call ended");
                    }
                    Err(e) => println!("hangup error: {}", e),
                },
                None => println!("no active call"),
            },
            ConnectionState::Chatting => {
                // disconnect from active chat peer, set state back
                *connection_state = ConnectionState::Available;
                println!("chat ended");
            }
            _ => println!("nothing to hang up"),
        },

        _ => println!("unknown command"),
    }
    Ok(false)
}

pub async fn handle_swarm_event(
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
            println!("you are now connected to {}", peer_id);
        }

        SwarmEvent::ConnectionClosed { .. } => {}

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

                    if !connected.contains(&pid) {
                        if let Err(e) = swarm.dial(addr.clone()) {
                            async_println(&format!("(failed to auto-dial {}: {})", pid, e))
                                .await?;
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

        _ => {}
    }
    Ok(())
}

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
