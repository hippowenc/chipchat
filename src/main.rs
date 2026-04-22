use std::error::Error;
use std::{fs, io};
use alloy_signer_local::PrivateKeySigner;
mod user;
mod crypto;

use user::user::User;

const IDENTITY: &str = "src/user/identity.key";

fn main() -> Result<(), Box<dyn Error>>  {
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
    println!("please enter your name");
    let mut username = String::new();
    io::stdin().read_line(&mut username)?;
    println!("here is your username: {}", username);
    let mut you = User::create_user(username, signer.clone());
    println!("address is {}", signer.address());

    let mut text = String::new();
    while true{
       io::stdin().read_line(&mut text)?;
        println!("{}", text);
        let my_msg = you.sign_message(text.clone());
        //send the message to the server: ...TBD
    }
    Ok(())
}


