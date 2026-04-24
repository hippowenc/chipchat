use alloy_signer::Signer;
use alloy_signer_local::PrivateKeySigner;
use alloy_primitives::Address;
use crate::crypto::message::{Message, Msg_type};
pub struct User{
    pub username:String,
    pub address: Address,
    pub signer: PrivateKeySigner,
}

impl User{
    pub fn create_user(username:String, signer: PrivateKeySigner)-> User{
        let address = signer.address();
        User {
            username,
            address,
            signer,
        }
    }

    pub async fn sign_message(&mut self, payload: String) -> Result<Message, Box<dyn std::error::Error>>{
        let to_sign = format!("{}:{}", payload, self.address);
        let signature = self.signer.sign_message(to_sign.as_bytes()).await?;
        Ok(Message{
            msg_type: Msg_type::NewChat,
            payload,
            addr: self.address,
            signature: signature.to_string(),
        })
    }
}
