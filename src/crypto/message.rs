use alloy_primitives::{Address, Signature};
use serde::{Serialize, Deserialize};

#[derive(Serialize, Deserialize)]
pub struct Message {
    pub payload: String,
    pub addr: Address,
    pub signature: Signature,
}
