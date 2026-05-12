use libp2p::{gossipsub, identify, rendezvous, relay, dcutr, swarm::NetworkBehaviour};
use libp2p_stream as stream;
use crate::constants::{GOSSIP_MESH_D, GOSSIP_MESH_D_LO, GOSSIP_MESH_D_HI, GOSSIP_MESH_D_OUT};

#[derive(NetworkBehaviour)]
pub struct ClientBehaviour {
    pub identify: identify::Behaviour,
    pub rendezvous: rendezvous::client::Behaviour,
    pub relay_client: relay::client::Behaviour,
    pub dcutr: dcutr::Behaviour,
    pub gossipsub: gossipsub::Behaviour,
    pub stream: stream::Behaviour,
}

fn content_id(msg: &gossipsub::Message) -> gossipsub::MessageId {
    let mut h: u64 = 14_695_981_039_346_656_037;
    for &b in &msg.data {
        h ^= b as u64;
        h = h.wrapping_mul(1_099_511_628_211);
    }
    gossipsub::MessageId::from(h.to_be_bytes().to_vec())
}

pub fn build_gossipsub() -> gossipsub::Behaviour {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    use std::time::Duration;

    // Deduplicate messages by content hash so the same payload re-floodin through the mesh is recognized as a single message. Without this,
    // gossipsub assigns random IDs and the network rebroadcasts forever.
    let message_id_fn = |msg: &gossipsub::Message| {
        let mut hasher = DefaultHasher::new();
        msg.data.hash(&mut hasher);
        gossipsub::MessageId::from(hasher.finish().to_string())
    };

    let config = gossipsub::ConfigBuilder::default()
        .heartbeat_interval(Duration::from_secs(1))
        // Application layer signs each Message with the user's Ethereum key, so we don't need redundant libp2p-layer signatures.
        // Permissive lets unsigned messages through to our handler, where we verify the Ethereum signature instead.
        .validation_mode(gossipsub::ValidationMode::Permissive)
        .message_id_fn(message_id_fn)
        .mesh_n(GOSSIP_MESH_D)
        .mesh_n_low(GOSSIP_MESH_D_LO)
        .mesh_n_high(GOSSIP_MESH_D_HI)
        .mesh_outbound_min(GOSSIP_MESH_D_OUT)
        .build()
        .expect("gossipsub config is valid");

    gossipsub::Behaviour::new(
        gossipsub::MessageAuthenticity::Anonymous,
        config,
    )
        .expect("gossipsub behaviour is valid")
}
