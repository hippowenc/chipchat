use std::collections::HashMap;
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
    rendezvous,
    Multiaddr, PeerId, SwarmBuilder,
    StreamProtocol,
};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::sync::mpsc;
use tokio::time;

mod constants;
mod crypto;
mod helper;
mod network;
mod user;
mod util;

use constants::*;
use helper::{ConnectionState, StateEvent, async_println, handle_swarm_event, handle_user_input, load_nicknames, print_prompt};
use network::behaviour::{build_gossipsub, ClientBehaviour};
use network::gossip::chat_topic;
use network::chat;
use user::user::User;
use libp2p::{noise, tcp, yamux};

use libp2p_stream as stream;
use crate::network::audio;


#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {

    //this is where our application state is stored
    let mut peers: Vec<(PeerId, Multiaddr)> = Vec::new();
    let mut direct_peers: std::collections::HashSet<PeerId> = std::collections::HashSet::new();
    let mut registered = false;
    let mut nicknames: HashMap<PeerId, String> = load_nicknames();
    let mut connection_state = ConnectionState::Disconnected;
    let (state_tx, mut state_rx) = mpsc::channel::<StateEvent>(32);
    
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

    let mut user = User::create_user(signer.clone());

    let mut swarm = SwarmBuilder::with_existing_identity(libp2p_keypair.clone())
        .with_tokio()
        .with_tcp(
            tcp::Config::default(),
            noise::Config::new,
            || yamux::Config::default(),
        )?
        .with_quic()
        .with_dns()?
        .with_relay_client(noise::Config::new, || yamux::Config::default())?
        .with_behaviour(|kp, relay_client| ClientBehaviour {
            identify: identify::Behaviour::new(
                identify::Config::new("/chat/1.0.0".to_string(), kp.public())
                    .with_agent_version("chat-client".to_string()),
            ),
            rendezvous: rendezvous::client::Behaviour::new(kp.clone()),
            relay_client,
            dcutr: dcutr::Behaviour::new(kp.public().to_peer_id()),
            gossipsub: build_gossipsub(),
            stream: stream::Behaviour::new(),
        })?
        .with_swarm_config(|cfg| {
            cfg.with_idle_connection_timeout(Duration::from_secs(IDLE_TIMEOUT_SECS))
        })
        .build();

    swarm.listen_on(LISTEN_ADDR.parse()?)?;
    swarm.listen_on(LISTEN_ADDR_TCP.parse()?)?;
    swarm.behaviour_mut().gossipsub.subscribe(&chat_topic())?;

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
    
    let mut incoming_chats = swarm
    .behaviour()
    .stream
    .new_control()
        .accept(StreamProtocol::new(CHAT_PROTOCOL))?;

    //clones the transmitter
    let state_tx_calls = state_tx.clone();
    tokio::spawn(async move {
        while let Some((peer_id, stream)) = incoming_calls.next().await {
            let tx = state_tx_calls.clone();
            tokio::spawn(audio::handle_inbound_call(stream, peer_id, tx));
        }
    });

    let state_tx_chats = state_tx.clone();
    tokio::spawn(async move {
        while let Some((peer_id, stream)) = incoming_chats.next().await {
            let tx = state_tx_chats.clone();
            tokio::spawn(chat::handle_inbound_chat(stream, peer_id, tx));
        }
    });
    async_println("connecting to rendezvous server...".to_string()).await?;


    let mut stdin = BufReader::new(tokio::io::stdin()).lines();
    let mut discover_tick = time::interval(Duration::from_secs(DISCOVERY_INTERVAL_SECS));
    discover_tick.tick().await;

    loop {
        tokio::select! {
            maybe_line = stdin.next_line() => {
                match maybe_line? {
                    Some(line) => {
                        if handle_user_input(line.trim(), &mut swarm, &peers, &mut nicknames, &mut connection_state, &state_tx, &mut direct_peers).await? {
                            break;
                        }
                        print_prompt().await?;
                    }
                    None => break,
                }
            }

            event = swarm.select_next_some() => {
                handle_swarm_event(
                    event,
                    &mut swarm,
                    server_peer_id,
                    &mut peers,
                    &mut registered,
                    &mut connection_state,
                    &mut direct_peers,
                ).await?;
            }

            Some(evt) = state_rx.recv() => {
                match evt {
                    StateEvent::ChatStarted(_, chat) => connection_state = ConnectionState::Chatting(chat),
                    StateEvent::CallStarted(_, call) => connection_state = ConnectionState::Calling(call),
                    StateEvent::ChatEnded(_)
                    | StateEvent::CallEnded(_) => connection_state = ConnectionState::Available,
                }
            }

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

            _ = tokio::signal::ctrl_c() => {
                async_println("shutting down".to_string()).await?;
                break;
            }
        }
    }

    Ok(())
}
