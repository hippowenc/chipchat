pub const IDENTITY: &str = "src/user/identity.key";
pub const LIBP2P_IDENTITY: &str = "src/user/libp2p.key";
pub const VM_IP: &str = "35.223.40.184";

pub const VM_LISTENING_PORT: &str = "3478";
// paste the PeerId printed by the stun server on first run
pub const VM_PEER_ID: &str = "12D3KooWPbWLtvNUwoiACPh1mxWCvNvnhDkYWrfnfSj25Syo5SqR";


// network behaviour tuning
pub const LISTEN_ADDR: &str = "/ip4/0.0.0.0/udp/0/quic-v1";
pub const LISTEN_ADDR_TCP: &str = "/ip4/0.0.0.0/tcp/0";
pub const CHAT_NAMESPACE: &str = "chat";
pub const DISCOVERY_INTERVAL_SECS: u64 = 30;
pub const IDLE_TIMEOUT_SECS: u64 = 300;
pub const STREAM_OPEN_TIMEOUT: u64 = 5;
pub const GOSSIP_TOPIC: &str = "chat";

pub const GOSSIP_MESH_D: usize = 2;
pub const GOSSIP_MESH_D_LO: usize = 1;
pub const GOSSIP_MESH_D_HI: usize = 4;
pub const GOSSIP_MESH_D_OUT: usize = 1;

// audio streaming constants
pub const AUDIO_PROTOCOL: &str = "/chat/audio/1.0.0";
pub const CHAT_PROTOCOL: &str = "/chat/text/1.0.0";
pub const AUDIO_SAMPLE_RATE: u32 = 16000;
pub const AUDIO_FRAME_SIZE: usize = 160;
pub const AUDIO_JITTER_BUFFER_MAX: u64 = 50;
pub const AUDIO_FALLBACK_INPUT: &str = "audio_input.raw";
pub const AUDIO_FALLBACK_OUTPUT: &str = "audio_output.raw";
pub const AUDIO_HEADER_SIZE: usize = 16;
pub const AUDIO_SAMPLE_OFFSET: usize = 8;
pub const AUDIO_LEN_OFFSET: usize = 12;