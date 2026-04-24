use alloy_primitives::{Address, Signature};
use serde::{Serialize, Deserialize};

#[derive(Serialize, Deserialize, Debug)]
pub enum Msg_type{
    Hello,
    NewChat,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct Message {
    pub msg_type: Msg_type,
    pub payload: String,
    pub addr: Address,
    pub signature: String,
}

impl Message {
    pub fn verify(&self)-> Result<bool, Box<dyn std::error::Error>>{
        let signing_payload = format!("{}:{}", self.payload, self.addr);
        let signature = self.signature.parse::<Signature>()?;
        match signature.recover_address_from_msg(signing_payload.as_bytes()) {
            Ok(recovered) => Ok(recovered == self.addr),
            Err(e) => Err(e.into()),
        }

    }
}
