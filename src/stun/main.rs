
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
use finalproject_lib::user::user::User;
use finalproject_lib::util::send_data;
use std::sync::atomic::{AtomicU64, Ordering};
use alloy_signer_local::PrivateKeySigner;

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>>{
    let signer = PrivateKeySigner::random();
    let mut you = User::create_user("gcloud STUN server".to_string(), signer.clone());


    let listener = TcpListener::bind(format!("{}:{}", VM_IP, VM_LISTENING_PORT))
        .await?;
    println!("Listening on {}", VM_IP);
        let connection_state: Arc<Mutex<HashMap<u64, Connection>>> = Arc::new(Mutex::new(HashMap::new()));
    static id_counter: AtomicU64 = AtomicU64::new(0);
    loop{
        let (stream, addr) = listener.accept().await?;
        let connections = Arc::clone(&connection_state);
        let id = id_counter.fetch_add(1, Ordering::Relaxed);
        tokio::spawn(async move {
            handle_connection(stream, addr, connections, id).await;
        });
    }
}

async fn handle_connection(mut stream:  TcpStream, addr: SocketAddr, connections: Arc<Mutex<HashMap<u64,Connection>>>, id:u64)
    -> Result<(), Box<dyn Error>>{

    //parses message
    let mut msg_len = [0u8; 4];
    stream.read_exact(&mut msg_len).await?;
    let msg_len = u32::from_be_bytes(msg_len);
    let mut msg = vec![0u8; msg_len as usize];
    stream.read_exact(&mut msg).await?;
    let message: Message = serde_json::from_slice(&msg)?;

    //adds connection to shared state
    let mut connection = Connection::new(stream, message.addr.to_string()).await;
    connections.lock().await.insert(id, connection);

    //creates list of available connections who are open to being chatted with
    let mut connections_list: Vec<(u64, String)> = Vec::new();
    let conn_cpy = connections.lock().await;
    for (key, conn) in conn_cpy.iter() {
            connections_list.push((*key, conn.address.clone()));
    }
    //sends vect


    Ok(())
}