use libp2p::{
    noise, tcp, yamux,
    SwarmBuilder,
    swarm::NetworkBehaviour,
    identity::Keypair,
    Swarm,
};
use std::error::Error;
use std::time::Duration;

//how long an idle connection is kept alive
const IDLE_CONNECTION_TIMEOUT_SECS: u64 = 300;

//builds and returns a configured libp2p Swarm
pub async fn build_swarm<B>(
    keypair: Keypair,
    behaviour_fn: impl FnOnce(&Keypair) -> B,
) -> Result<Swarm<B>, Box<dyn Error>>
where
    B: NetworkBehaviour,
{
    let swarm = SwarmBuilder::with_existing_identity(keypair)
        .with_tokio()
        .with_tcp(
            tcp::Config::default().nodelay(true),
            noise::Config::new,
            || yamux::Config::default(),
        )?
        .with_quic() //QUIC handles its own encryption
        .with_dns()? //wraps both transports so hostnames resolve correctly
        .with_behaviour(|kp| behaviour_fn(kp))?
        .with_swarm_config(|cfg| {
            //keep connections alive long enough for chat sessions
            cfg.with_idle_connection_timeout(Duration::from_secs(
                IDLE_CONNECTION_TIMEOUT_SECS,
            ))
        })
        .build();

    Ok(swarm)
}