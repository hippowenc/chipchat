use std::net::Ipv4Addr;

struct Connection{
    stream: TcpStream,
    address: String,
    username: String,
}

impl Connection {
    async fn new(stream: TcpStream, address: String, username: String) -> Connection {
        Connection {
            stream: stream,
            address: address,
            username: username,
        }
    }
}