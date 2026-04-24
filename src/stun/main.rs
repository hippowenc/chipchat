use tokio::net::TcpListener;
use constants::*;
use serde:: {Serialize, Deserialize };


#[tokio::main]
fn main() -> Result<(), Box<dyn Error>>{

    //let connections = Arc::new(Mutex::new<int>>;
    let listener = TcpListener::bind(VM_IP:VM_LISTENING_PORT).await?;
    println!("Listening on {}", VM_IP);
        connection_state = Arc::new(Mutex::new(Vec<Connection>::new()));
    loop{
        let Ok((stream, addr)) = listener.accept().await?;
        tokio::spawn(async move {
            handle_connection(stream, addr).await;
        });
    }
    Ok(())
}

async fn handle_connection(stream: TcpStream, addr: SocketAddr, connections: Arc<Mutex<Connection>>)
    -> Result<(), Box<dyn Error>>{
    let mut msg_len = [0u8; 4];
    stream.read_exact(&mut msg_len).await?;
    let msg_len = u32::from_be_bytes(msg_len);
    let mut msg = vec![0u8; msg_len as usize];
    stream.read_exact(&mut msg).await?;
    let message: Message = serde_json::from_slice(&data)?;
    let mut connection = Connection::new(message)
}