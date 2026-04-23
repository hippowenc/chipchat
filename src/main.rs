use std::error::Error;
use std::{fs, io};
use alloy_signer::k256::sha2::digest::Mac;
use alloy_signer_local::PrivateKeySigner;
use serde:: {Serialize, Deserialize };
use tokio;
mod user;
mod crypto;
mod network;

use user::user::User;
use crate::crypto::message::Message;

const IDENTITY: &str = "src/user/identity.key";

//this function does not actually send any data!! it just writes it
//to a file called test.txt
async fn send_data(you: &mut User, text: String) -> Result<(), Box<dyn Error>> {
    let my_msg = you.sign_message(text.clone()).await?;
    let to_send = serde_json::to_vec(&my_msg)?;
    println!("{:#?}", my_msg);
    //TODO actually add logic that actually sends the data across the network
    fs::write("test.txt", to_send)?;
    Ok(())
}
async fn read_data (you: &mut User, data: Vec<u8>) -> Result<Message, Box<dyn Error>> {
    let message: Message = serde_json::from_slice(&data)?;
    Ok((message))
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>>  {

    //user identity stored in indentity.key; this is their secret key.
    //if DNE creates a secret key, if it does exist then loads from file.
    let signer = if fs::exists(IDENTITY)?{
        let bytes = fs::read(IDENTITY)?;
        let arr: [u8; 32] = bytes.try_into().expect("incorrect length");
        PrivateKeySigner::from_bytes(&arr.into())?
    }
    else {
        let signer = PrivateKeySigner::random();
        fs::write(IDENTITY, signer.credential().to_bytes())?;
        signer
    };
    //asks user for username to create user
    //TODO: Startup sequence should involve contacting GCP STUN server for available chat partners.
    //TODO: will set this up later
    println!("please enter your name");
    let mut username = String::new();
    io::stdin().read_line(&mut username)?;
    println!("here is your username: {}", username);
    let mut you = User::create_user(username, signer.clone());

    //prompts user for message
    //TODO: extend this into a loop so a user can send multiple messages
    println!("enter the message you'd like to send");
    let mut text = String::new();
    io::stdin().read_line(&mut text)?;
    println!("{}", text);
    send_data(&mut you, text).await;


    //TODO: replace dummy logic that reads data from file with data from network
    let incoming_data: Vec<u8> = fs::read("test.txt")?;
    let new_msg = read_data(&mut you, incoming_data).await?;
    //prints recovered msg structure to screen
    println!("{:#?}", new_msg);
    if new_msg.verify()?{
        println!("verification worked");
    }
    else{
        println!("verification failed");
    }
    Ok(())
}


