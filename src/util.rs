/*this file contains functions that can / should be used across parts of this
program.*/
use std::error::Error;
use serde::Serialize;
use tokio::net::TcpStream;
use crate::user::user::User;
use tokio::io::AsyncWriteExt;

//generic send data function is able to send anything that is serializable
pub async fn send_data<T: Serialize>(data: &T, stream: &mut TcpStream) ->
Result<(), Box<dyn Error>> {
    let bytes = serde_json::to_vec(data)?;
    let len = (bytes.len() as u32).to_be_bytes();
    stream.write_all(&len).await?;
    stream.write_all(&bytes).await?;
    Ok(())
}
