use std::error::Error;
use std::fs;
use libp2p::{
    identify, relay, rendezvous,
    swarm::{NetworkBehaviour, SwarmEvent},
    identity::Keypair,
    SwarmBuilder, noise, tcp, yamux,
    futures::StreamExt,
};
use std::time::Duration;
use finalproject_lib::constants::{VM_LISTENING_PORT, IDLE_TIMEOUT_SECS};

#[derive(NetworkBehaviour)]
struct ServerBehaviour {
    identify: identify::Behaviour,
    rendezvous: rendezvous::server::Behaviour,
    relay: relay::Behaviour,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    const SERVER_KEY_PATH: &str = "src/user/stun.key";
    let keypair = if fs::exists(SERVER_KEY_PATH)? {
        let bytes = fs::read(SERVER_KEY_PATH)?;
        Keypair::from_protobuf_encoding(&bytes)?
    } else {
        let kp = Keypair::generate_ed25519();
        fs::write(SERVER_KEY_PATH, kp.to_protobuf_encoding()?)?;
        kp
    };

    let mut swarm = SwarmBuilder::with_existing_identity(keypair.clone())
        .with_tokio()
        .with_tcp(
            tcp::Config::default(),
            noise::Config::new,
            || yamux::Config::default(),
        )?
        .with_quic()
        .with_dns()?
        .with_behaviour(|kp| ServerBehaviour {
            identify: identify::Behaviour::new(
                identify::Config::new("/chat/1.0.0".to_string(), kp.public())
            ),
            rendezvous: rendezvous::server::Behaviour::new(
                rendezvous::server::Config::default()
            ),
            relay: relay::Behaviour::new(kp.public().to_peer_id(), relay::Config {
                max_circuit_duration: Duration::from_secs(3600),
                max_circuit_bytes: 2 * 1024 * 1024 * 1024,
                ..relay::Config::default()
            }),
        })?
        .with_swarm_config(|cfg| {
            cfg.with_idle_connection_timeout(Duration::from_secs(IDLE_TIMEOUT_SECS))
        })
        .build();

    let port: u16 = VM_LISTENING_PORT.parse()?;
    swarm.add_external_address(format!("/ip4/{}/udp/{}/quic-v1", finalproject_lib::constants::VM_IP, port).parse()?);
    swarm.add_external_address(format!("/ip4/{}/tcp/{}", finalproject_lib::constants::VM_IP, port).parse()?);
    swarm.listen_on(format!("/ip4/0.0.0.0/udp/{}/quic-v1", port).parse()?)?;
    swarm.listen_on(format!("/ip4/0.0.0.0/tcp/{}", port).parse()?)?;

    println!("Server PeerId: {}", swarm.local_peer_id());
    println!("Listening on port {}", port);

    loop {
        match swarm.select_next_some().await {
            SwarmEvent::NewListenAddr { address, .. } => {
                println!("Listening on {}", address);
            }
            SwarmEvent::ConnectionEstablished { peer_id, .. } => {
                println!("Peer connected: {}", peer_id);
            }
            SwarmEvent::ConnectionClosed { peer_id, .. } => {
                println!("Peer disconnected: {}", peer_id);
            }
            SwarmEvent::Behaviour(ServerBehaviourEvent::Rendezvous(
                rendezvous::server::Event::PeerRegistered { peer, registration }
            )) => {
                println!("Peer registered: {} at namespace {}", peer, registration.namespace);
            }
            SwarmEvent::Behaviour(ServerBehaviourEvent::Rendezvous(
                rendezvous::server::Event::DiscoverServed { enquirer, registrations }
            )) => {
                println!("Served {} registrations to {}", registrations.len(), enquirer);
            }
            _ => {}
        }
    }
}
