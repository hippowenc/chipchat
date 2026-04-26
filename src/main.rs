use std::error::Error;
use std::{fs, io};
use alloy_signer::k256::sha2::digest::Mac;
use alloy_signer_local::PrivateKeySigner;
use serde:: {Serialize, Deserialize };
use tokio;
use tokio::io::AsyncReadExt;

mod user;
mod crypto;
mod network;
mod constants;
mod util;

use user::user::User;
use crate::crypto::message::Message;
use constants::*;
use tokio::net::TcpStream;
use util::send_data;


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
    let mut you = User::create_user(username.clone(), signer.clone());

    //initiates connection to STUN server
    let mut stun_stream = TcpStream::connect(format!("{}:{}", VM_IP, VM_LISTENING_PORT))
        .await?;
    let init_message = you.sign_message(username.clone()).await?;
    send_data(&init_message, &mut stun_stream).await?;

    //prompts user for message. Will come back to this code later do not delete
    // println!("enter the message you'd like to send");
    // let mut text = String::new();
    // stun_stream.read_to_string(&mut text).await?;
    // println!("{}", text);
    // send_data(&mut you, text, &stun_stream).await?;


    let incoming_data: Vec<u8> = fs::read("test.txt")?;
    let new_msg: Message = serde_json::from_slice(&incoming_data)?;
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


