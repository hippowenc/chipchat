use libp2p::gossipsub;
use crate::crypto::message::Message;
use crate::constants::GOSSIP_TOPIC;

pub fn chat_topic() -> gossipsub::IdentTopic {
    gossipsub::IdentTopic::new(GOSSIP_TOPIC)
}

pub fn parse_inbound(data: &[u8]) -> Result<Message, serde_json::Error> {
    serde_json::from_slice(data)
}
