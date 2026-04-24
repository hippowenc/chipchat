use tokio::net::TcpStream;

pub enum ConnectionState {
    ValidateUname,
    Idle,
    Chatting
}

pub struct Connection{
    stream: TcpStream,
    address: String,
    state: ConnectionState,
}

impl Connection {
    pub async fn new(stream: TcpStream, address: String) -> Connection {
        Connection {
            stream: stream,
            address: address,
            state: ConnectionState::ValidateUname,
        }
    }
}