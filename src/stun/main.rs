
mod connection;

use tokio::net::{TcpListener, TcpStream};
use tokio::io::AsyncReadExt;
use tokio::sync::Mutex;
use std::error::Error;
use std::net::SocketAddr;
use std::sync::Arc;
use std::collections::HashMap;
use connection::Connection;
use finalproject_lib::crypto::message::Message;
use finalproject_lib::constants::*;


#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>>{

    let listener = TcpListener::bind(format!("{}:{}", VM_IP, VM_LISTENING_PORT))
        .await?;
    println!("Listening on {}", VM_IP);
        let connection_state: Arc<Mutex<HashMap<String, Connection>>> = Arc::new(Mutex::new(HashMap::new()));
    loop{
        let (stream, addr) = listener.accept().await?;
        let connections = Arc::clone(&connection_state);
        tokio::spawn(async move {
            handle_connection(stream, addr, connections).await;
        });
    }
}

async fn validate_username(connection: &Connection, connections: &Arc<Mutex<HashMap<String,Connection>>>,
username: &String) -> Result<bool, Box<dyn Error>> {
    let connections = connections.lock().await;
    Ok(connections.contains_key(username))

}

async fn handle_connection(mut stream:  TcpStream, addr: SocketAddr, connections: Arc<Mutex<HashMap<String,Connection>>>)
    -> Result<(), Box<dyn Error>>{
    let mut msg_len = [0u8; 4];
    stream.read_exact(&mut msg_len).await?;
    let msg_len = u32::from_be_bytes(msg_len);
    let mut msg = vec![0u8; msg_len as usize];
    stream.read_exact(&mut msg).await?;
    let message: Message = serde_json::from_slice(&msg)?;
    //payload here is the proposed username of the user to be determined if available
    let mut connection = Connection::new(stream, message.addr.to_string()).await;
    if validate_username(&connection, &connections, &message.payload).await?{
        connections.lock().await.insert(message.payload.clone(), connection);
        //TODO: send communication to the user that their username was accepted
        //the send & read data functions in PROJECTROOT/main.rs should likely be
        //moved to a util.rs file and imported here instead of being rewritten
    }
    else{
        //TODO: send communication to user that their username was denied
    }

    //first thing that needs to be done is to validate the proposed username
    Ok(())
}