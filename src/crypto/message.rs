use alloy_primitives::{Address, Signature};
use serde::{Serialize, Deserialize};

#[derive(Serialize, Deserialize, Debug)]
pub struct Message {
    pub payload: String,
    pub addr: Address,
    pub signature: Signature,
}
