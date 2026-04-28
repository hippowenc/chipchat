pub const IDENTITY: &str = "src/user/identity.key";
pub const LIBP2P_IDENTITY: &str = "src/user/libp2p.key";
pub const VM_IP: &str = "127.0.0.1";
//pub const VM_IP: &str = "35.223.40.184";

pub const VM_LISTENING_PORT: &str = "7200";
// paste the PeerId printed by the stun server on first run
pub const VM_PEER_ID: &str = "12D3KooWRLg2xGcaBYLkZ9oFUWs5rbbE4FzphZxNVzZT84R4twJL";


// network behaviour tuning
pub const LISTEN_ADDR: &str = "/ip4/0.0.0.0/tcp/0";
pub const CHAT_NAMESPACE: &str = "chat";
pub const DISCOVERY_INTERVAL_SECS: u64 = 30;
pub const IDLE_TIMEOUT_SECS: u64 = 300;
pub const GOSSIP_TOPIC: &str = "chat";

pub const GOSSIP_MESH_D: usize = 2;
pub const GOSSIP_MESH_D_LO: usize = 1;
pub const GOSSIP_MESH_D_HI: usize = 4;
pub const GOSSIP_MESH_D_OUT: usize = 1;
