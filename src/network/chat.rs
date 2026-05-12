use libp2p::{PeerId, StreamProtocol};
use libp2p_stream::Control;
use futures::io::{AsyncReadExt, AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::mpsc;

use crate::constants::{CHAT_PROTOCOL, STREAM_OPEN_TIMEOUT};
use crate::helper::{async_println, print_prompt, StateEvent};

#[derive(Debug)]
pub struct ChatSession {
    msg_tx: mpsc::Sender<String>,
}

impl ChatSession {
    pub async fn send_message(&self, msg: String) -> Result<(), Box<dyn std::error::Error>> {
        self.msg_tx.send(msg).await?;
        Ok(())
    }

    pub async fn hangup(self) -> Result<(), Box<dyn std::error::Error>> {
        // By consuming `self`, `msg_tx` is dropped.
        // This causes the background task to stop waiting on `msg_rx.recv().await` and the stream to be closed.
        Ok(())
    }
}

pub async fn start_chat(
    peer_id: PeerId,
    mut control: Control,
    state_tx: mpsc::Sender<StateEvent>,
) -> Result<ChatSession, Box<dyn std::error::Error>> {
    let _ = async_println(format!("[chat] opening stream to {}...", peer_id)).await;

    let stream = tokio::time::timeout(
        std::time::Duration::from_secs(STREAM_OPEN_TIMEOUT),
        control.open_stream(peer_id, StreamProtocol::new(CHAT_PROTOCOL))
    )
        .await
        .map_err(|_| format!("timed out opening stream to {}", peer_id))?
        .map_err(|e| format!("failed to open stream to {}: {}", peer_id, e))?;

    let _ = async_println(format!("[chat] stream opened to {}", peer_id)).await;

    let (reader, mut writer) = stream.split();

    // Channel for taking strings from the UI and sending them to the network
    let (msg_tx, mut msg_rx) = mpsc::channel::<String>(32);

    tokio::spawn(async move {
        while let Some(msg) = msg_rx.recv().await {
            let mut bytes = msg.into_bytes();
            bytes.push(b'\n');
            if writer.write_all(&bytes).await.is_err() {
                break;
            }
        }
        let _ = writer.close().await;
    });

    tokio::spawn(async move {
        let mut buf_reader = BufReader::new(reader);
        let mut line = String::new();
        loop {
            line.clear();
            match buf_reader.read_line(&mut line).await {
                Ok(0) => {
                    let _ = async_println(format!("[chat] session with {} ended", peer_id)).await;
                    break;
                }
                Ok(_) => {
                    let _ = async_println(format!("[{}] {}", peer_id, line.trim_end())).await;
                }
                Err(e) => {
                    let _ = async_println(format!("[chat] read error from {}: {}", peer_id, e)).await;
                    break;
                }
            }
        }
        let _ = state_tx.send(StateEvent::ChatEnded(peer_id)).await;
    });

    Ok(ChatSession { msg_tx })
}

pub async fn handle_inbound_chat(
    stream: libp2p::Stream,
    peer_id: PeerId,
    state_tx: mpsc::Sender<StateEvent>,
) {
    let _ = async_println(format!("[chat] incoming chat session from {}", peer_id)).await;
    let _ = print_prompt().await;

    let (reader, mut writer) = stream.split();

    let (msg_tx, mut msg_rx) = mpsc::channel::<String>(32);
    tokio::spawn(async move {
        while let Some(msg) = msg_rx.recv().await {
            let mut bytes = msg.into_bytes();
            bytes.push(b'\n');
            if writer.write_all(&bytes).await.is_err() {
                break;
            }
        }
        let _ = writer.close().await;
    });

    let session = ChatSession { msg_tx };
    let _ = state_tx.send(StateEvent::ChatStarted(peer_id, session)).await;

    let mut buf_reader = BufReader::new(reader);
    let mut line = String::new();
    loop {
        line.clear();
        match buf_reader.read_line(&mut line).await {
            Ok(0) => {
                let _ = async_println(format!("[chat] session with {} ended", peer_id)).await;
                let _ = print_prompt().await;
                break;
            }
            Ok(_) => {
                let _ = async_println(format!("[{}] {}", peer_id, line.trim_end())).await;
                let _ = print_prompt().await;

            }
            Err(e) => {
                let _ = async_println(format!("[chat] read error from {}: {}", peer_id, e)).await;
                let _ = print_prompt().await;
                break;
            }
        }
    }

    let _ = state_tx.send(StateEvent::ChatEnded(peer_id)).await;
}