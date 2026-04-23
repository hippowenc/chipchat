use libp2p::{Multiaddr, PeerId};
use std::fmt;

//represents a remote peer on the network
#[derive(Debug, Clone)]
pub struct Peer {
    pub peer_id: PeerId,
    pub addr: Multiaddr,
    pub username: String,
}

//configuration for how this node listens on the network
#[derive(Debug, Clone)]
pub struct NodeConfig {
    pub tcp_port: u16,
    pub quic_port: u16,
    pub listen_addr: String,
}

impl NodeConfig {
    pub fn new(tcp_port: u16, quic_port: u16, listen_addr: String) -> Self {
        NodeConfig {
            tcp_port,
            quic_port,
            listen_addr,
        }
    }

    //returns the TCP multiaddr this node will listen on
    pub fn tcp_multiaddr(&self) -> Result<Multiaddr, Box<dyn std::error::Error>> {
        let addr = format!("/ip4/{}/tcp/{}", self.listen_addr, self.tcp_port);
        Ok(addr.parse()?)
    }

    //returns the QUIC multiaddr this node will listen on
    pub fn quic_multiaddr(&self) -> Result<Multiaddr, Box<dyn std::error::Error>> {
        let addr = format!("/ip4/{}/udp/{}/quic-v1", self.listen_addr, self.quic_port);
        Ok(addr.parse()?)
    }
}

impl Peer {
    pub fn new(peer_id: PeerId, addr: Multiaddr, username: String) -> Self {
        Peer {
            peer_id,
            addr,
            username,
        }
    }
}

impl fmt::Display for Peer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}@{} ({})", self.username, self.addr, self.peer_id)
    }
}