use std::error::Error;
use std::{fs, io};
use alloy_signer_local::PrivateKeySigner;
use tokio;
use libp2p::{
    identify, rendezvous, dcutr,
    swarm::{NetworkBehaviour, SwarmEvent},
    identity::Keypair,
    SwarmBuilder, noise, tcp, yamux,
    futures::StreamExt,
    Multiaddr, PeerId,
};
use std::time::Duration;
use std::str::FromStr;

mod user;
mod crypto;
mod network;
mod constants;
mod util;

use user::user::User;
use constants::*;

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
        let arr: [u8; 32] = bytes.try_into().expect("incorrect length");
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

    println!("please enter your name");
    let mut username = String::new();
    io::stdin().read_line(&mut username)?;
    let username = username.trim().to_string();
    println!("username: {}", username);

    let mut you = User::create_user(username.clone(), signer.clone());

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
                    .with_agent_version(username.clone())
            ),
            rendezvous: rendezvous::client::Behaviour::new(kp.clone()),
            dcutr: dcutr::Behaviour::new(kp.public().to_peer_id()),
        })?
        .with_swarm_config(|cfg| {
            cfg.with_idle_connection_timeout(Duration::from_secs(300))
        })
        .build();

    swarm.listen_on("/ip4/0.0.0.0/tcp/0".parse()?)?;

    let server_addr: Multiaddr = format!("/ip4/{}/tcp/{}", VM_IP, VM_LISTENING_PORT).parse()?;
    let server_peer_id = PeerId::from_str(VM_PEER_ID)?;
    swarm.dial(server_addr)?;

    println!("Connecting to rendezvous server...");

    // holds peers discovered from the rendezvous server
    let mut peers: Vec<(PeerId, Multiaddr)> = Vec::new();

    // loop until registered and discovery response received
    loop {
        match swarm.select_next_some().await {
            SwarmEvent::NewListenAddr { address, .. } => {
                swarm.add_external_address(address);
            }
            SwarmEvent::ConnectionEstablished { peer_id, .. } if peer_id == server_peer_id => {
                println!("Connected to rendezvous server");
                swarm.behaviour_mut().rendezvous.register(
                    rendezvous::Namespace::from_static("chat"),
                    server_peer_id,
                    None,
                )?;
                swarm.behaviour_mut().rendezvous.discover(
                    Some(rendezvous::Namespace::from_static("chat")),
                    None,
                    None,
                    server_peer_id,
                );
            }
            SwarmEvent::Behaviour(ClientBehaviourEvent::Rendezvous(
                rendezvous::client::Event::Registered { .. }
            )) => {
                println!("Registered with rendezvous server");
            }
            SwarmEvent::Behaviour(ClientBehaviourEvent::Rendezvous(
                rendezvous::client::Event::Discovered { registrations, .. }
            )) => {
                for reg in registrations {
                    let peer_id = reg.record.peer_id();
                    let addr = reg.record.addresses()[0].clone();
                    // don't add ourselves to the peer list
                    if peer_id != *swarm.local_peer_id() {
                        peers.push((peer_id, addr));
                    }
                }
                // discovery done — break into the REPL
                break;
            }
            _ => {}
        }
    }

    // REPL loop
    println!("\n--- connected. available peers ---");
    for (i, (peer_id, addr)) in peers.iter().enumerate() {
        println!("  [{}] {} at {}", i, peer_id, addr);
    }
    println!("----------------------------------");

    loop {
        println!("\ncommands: list | connect <index> | quit");
        let mut input = String::new();
        io::stdin().read_line(&mut input)?;
        let input = input.trim();

        match input {
            "list" => {
                for (i, (peer_id, addr)) in peers.iter().enumerate() {
                    println!("  [{}] {} at {}", i, peer_id, addr);
                }
            }
            "quit" => break,
            cmd if cmd.starts_with("connect ") => {
                let idx: usize = cmd["connect ".len()..].trim().parse()?;
                if let Some((peer_id, addr)) = peers.get(idx) {
                    println!("Connecting to {}...", peer_id);
                    swarm.dial(addr.clone())?;
                    //TODO on success branch into different function to handle a successful connection
                } else {
                    println!("invalid index");
                }
            }
            _ => println!("unknown command"),
        }
    }

    Ok(())
}
