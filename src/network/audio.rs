use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::StreamConfig;
use futures::io::{AsyncReadExt, AsyncWriteExt};
use libp2p::{StreamProtocol, PeerId};
use libp2p_stream::Control;
use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc;
use crate::constants::{AUDIO_PROTOCOL, AUDIO_SAMPLE_RATE, AUDIO_FRAME_SIZE, AUDIO_JITTER_BUFFER_MAX, AUDIO_FALLBACK_INPUT, AUDIO_FALLBACK_OUTPUT, STREAM_OPEN_TIMEOUT, AUDIO_HEADER_SIZE, AUDIO_LEN_OFFSET};
use crate::helper::{async_println, print_prompt, StateEvent};

//a single audio frame sent over the network
#[derive(Debug, Clone)]
pub struct AudioFrame {
    //monotonically increasing sequence number for ordering
    pub seq: u64,
    pub sample_rate: u32,
    //raw PCM samples as bytes
    pub samples: Vec<u8>,
}

impl AudioFrame {
    //serialize frame to bytes
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut buf = Vec::with_capacity(AUDIO_HEADER_SIZE + self.samples.len());
        buf.extend_from_slice(&self.seq.to_be_bytes());
        buf.extend_from_slice(&self.sample_rate.to_be_bytes());
        buf.extend_from_slice(&(self.samples.len() as u32).to_be_bytes());
        buf.extend_from_slice(&self.samples);
        buf
    }

    //deserialize frame from bytes
    pub fn from_bytes(data: &[u8]) -> Result<Self, Box<dyn std::error::Error>> {
        if data.len() < AUDIO_HEADER_SIZE {
            return Err("audio frame too short".into());
        }
        let seq = u64::from_be_bytes([
            data[0], data[1], data[2], data[3],
            data[4], data[5], data[6], data[7],
        ]);
        let sample_rate = u32::from_be_bytes([
            data[8], data[9], data[10], data[11],
        ]);
        let len = u32::from_be_bytes([
            data[12], data[13], data[14], data[15],
        ]) as usize;
        if data.len() < AUDIO_HEADER_SIZE + len {
            return Err("audio frame truncated".into());
        }
        Ok(AudioFrame {
            seq,
            sample_rate,
            samples: data[AUDIO_HEADER_SIZE..AUDIO_HEADER_SIZE + len].to_vec(),
        })
    }
}

//manages the state of an active audio call
#[derive(Debug)]
pub struct AudioCall {
    //channel to signal the capture task to stop
    stop_tx: mpsc::Sender<()>,
}

impl AudioCall {
    //signals the capture and playback tasks to stop
    pub async fn hangup(self) -> Result<(), Box<dyn std::error::Error>> {
        self.stop_tx.send(()).await?;
        Ok(())
    }
}

//start an outbound audio call to a peer.
//opens a direct /chat/audio/1.0.0 stream to the peer and streams
//microphone audio to them, while also playing back what they send.
//on headless systems, falls back to file I/O.
pub async fn start_call(
    peer_id: PeerId,
    mut control: Control,
    state_tx: mpsc::Sender<StateEvent>,
) -> Result<AudioCall, Box<dyn std::error::Error>> {
    //open a direct stream to the peer using our audio protocol
    // in chat::start_chat and audio::start_call
    let stream = tokio::time::timeout(
        std::time::Duration::from_secs(STREAM_OPEN_TIMEOUT),
        control.open_stream(peer_id, StreamProtocol::new(AUDIO_PROTOCOL))
    )
        .await
        .map_err(|_| format!("timed out opening stream to {}", peer_id))?
        .map_err(|e| format!("failed to open stream to {}: {}", peer_id, e))?;

    let (mut reader, mut writer) = stream.split();

    //channel for signaling shutdown
    let (stop_tx, mut stop_rx) = mpsc::channel::<()>(1);

    //channel carrying captured mic frames to the network sender task
    let (frame_tx, mut frame_rx) = mpsc::channel::<AudioFrame>(64);

    let frame_tx_clone = frame_tx.clone();
    tokio::spawn(async move {
        let err_msg = capture_audio(frame_tx_clone).await.err().map(|e| format!("[audio] capture error: {}", e));
        if let Some(msg) = err_msg {
            let _ = async_println(msg).await;
        }
    });

    let (stop_send_tx, mut stop_send_rx) = mpsc::channel::<()>(1);
    tokio::spawn(async move {
        let mut seq: u64 = 0;
        loop {
            tokio::select! {
                Some(mut frame) = frame_rx.recv() => {
                    frame.seq = seq;
                    seq += 1;
                    let bytes = frame.to_bytes();
                    if writer.write_all(&bytes).await.is_err() { break; }
                }
                _ = stop_send_rx.recv() => break,
            }
        }
        let _ = writer.close().await;
    });

    let playback_tx = start_playback();
    tokio::spawn(async move {
        let mut jitter_buf: BTreeMap<u64, AudioFrame> = BTreeMap::new();
        let mut next_seq: u64 = 0;

        loop {
            let mut header = [0u8; AUDIO_HEADER_SIZE];
            if reader.read_exact(&mut header).await.is_err() { break; }

            let len_bytes: [u8; 4] = match header[AUDIO_LEN_OFFSET..AUDIO_HEADER_SIZE].try_into() {
                Ok(b) => b,
                Err(_) => break,
            };
            let len = u32::from_be_bytes(len_bytes) as usize;

            let mut frame_buf = vec![0u8; AUDIO_HEADER_SIZE + len];
            frame_buf[..AUDIO_HEADER_SIZE].copy_from_slice(&header);
            if reader.read_exact(&mut frame_buf[AUDIO_HEADER_SIZE..]).await.is_err() { break; }

            let bad_frame_msg = match AudioFrame::from_bytes(&frame_buf) {
                Ok(frame) => {
                    jitter_buf.insert(frame.seq, frame);

                    while let Some(frame) = jitter_buf.remove(&next_seq) {
                        let _ = playback_tx.try_send(frame);
                        next_seq += 1;
                    }


                    if let Some(&oldest) = jitter_buf.keys().next() {
                        if oldest + AUDIO_JITTER_BUFFER_MAX < next_seq {
                            jitter_buf.remove(&oldest);
                        }
                    }
                    None
                }
                Err(e) => Some(format!("[audio] bad frame: {}", e)),
            };
            if let Some(msg) = bad_frame_msg {
                let _ = async_println(msg).await;
            }
        }

        let _ = async_println(format!("[audio] call with {} ended", peer_id)).await;
        let _ = state_tx.send(StateEvent::CallEnded(peer_id)).await;
    });

    //when stop_rx fires, signal the send task
    tokio::spawn(async move {
        let _ = stop_rx.recv().await;
        let _ = stop_send_tx.send(()).await;
    });

    Ok(AudioCall { stop_tx })
}

pub async fn handle_inbound_call(
    stream: libp2p::Stream,
    peer_id: PeerId,
    state_tx: mpsc::Sender<StateEvent>,
) {
    let _ = async_println(format!("[audio] incoming call from {}", peer_id)).await;
    let (mut reader, mut writer) = stream.split();

    //BTreeMap jitter buffer for inbound frames
    let mut jitter_buf: BTreeMap<u64, AudioFrame> = BTreeMap::new();
    let mut next_seq: u64 = 0;

    //channel for hangup signaling
    let (stop_tx, mut stop_rx) = mpsc::channel::<()>(1);

    //capture our own mic and send back
    let (frame_tx, mut frame_rx) = mpsc::channel::<AudioFrame>(64);
    tokio::spawn(async move {
        let err_msg = capture_audio(frame_tx).await.err().map(|e| format!("[audio] capture error: {}", e));
        if let Some(msg) = err_msg {
            let _ = async_println(msg).await;
        }
    });

    let (stop_send_tx, mut stop_send_rx) = mpsc::channel::<()>(1);
    tokio::spawn(async move {
        let mut seq: u64 = 0;
        loop {
            tokio::select! {
                Some(mut frame) = frame_rx.recv() => {
                    frame.seq = seq;
                    seq += 1;
                    let bytes = frame.to_bytes();
                    if writer.write_all(&bytes).await.is_err() { break; }
                }
                _ = stop_send_rx.recv() => break,
            }
        }
        let _ = writer.close().await;
    });

    //when stop_rx fires, signal the send task
    tokio::spawn(async move {
        let _ = stop_rx.recv().await;
        let _ = stop_send_tx.send(()).await;
    });

    let call = AudioCall { stop_tx };
    let _ = state_tx.send(StateEvent::CallStarted(peer_id, call)).await;
    let playback_tx = start_playback();

    loop {
        let mut header = [0u8; AUDIO_HEADER_SIZE];
        if reader.read_exact(&mut header).await.is_err() { break; }

        let len_bytes: [u8; 4] = match header[AUDIO_LEN_OFFSET..AUDIO_HEADER_SIZE].try_into() {
            Ok(b) => b,
            Err(_) => break,
        };
        let len = u32::from_be_bytes(len_bytes) as usize;

        let mut frame_buf = vec![0u8; AUDIO_HEADER_SIZE + len];
        frame_buf[..AUDIO_HEADER_SIZE].copy_from_slice(&header);
        if reader.read_exact(&mut frame_buf[AUDIO_HEADER_SIZE..]).await.is_err() { break; }

        let bad_frame_msg = match AudioFrame::from_bytes(&frame_buf) {
            Ok(frame) => {
                jitter_buf.insert(frame.seq, frame);
                while let Some(frame) = jitter_buf.remove(&next_seq) {
                    let _ = playback_tx.try_send(frame);
                    next_seq += 1;
                }
                None
            }
            Err(e) => Some(format!("[audio] bad frame: {}", e)),
        };
        if let Some(msg) = bad_frame_msg {
            let _ = async_println(msg).await;
        }
    }

    let _ = async_println(format!("[audio] call with {} ended", peer_id)).await;
    let _ = print_prompt().await;
    let _ = state_tx.send(StateEvent::CallEnded(peer_id)).await;
}

fn preferred_input_config(device: &cpal::Device) -> Option<StreamConfig> {
    device.default_input_config().ok().map(StreamConfig::from)
}

//captures audio from the default input device and sends frames
//into the provided channel. falls back gracefully if no device exists.
async fn capture_audio(
    frame_tx: mpsc::Sender<AudioFrame>,
) -> Result<(), Box<dyn std::error::Error>> {
    let host = cpal::default_host();

    let device = match host.default_input_device() {
        Some(d) => d,
        None => {
            let _ = async_println("[audio] no input device found, using file fallback".to_string()).await;
            return capture_from_file(frame_tx).await;
        }
    };

    let config = match preferred_input_config(&device) {
        Some(c) => c,
        None => {
            let _ = async_println("[audio] no input config, using file fallback".to_string()).await;
            return capture_from_file(frame_tx).await;
        }
    };
    let sample_rate = u32::from(config.sample_rate);
    let channels = config.channels;

    let (err_tx, mut err_rx) = mpsc::channel::<String>(1);

    //cpal callbacks are sync, so we use a sync channel to bridge to async
    let (sample_tx, mut sample_rx) = mpsc::channel::<Vec<f32>>(64);
    let sample_tx = Arc::new(Mutex::new(sample_tx));

    let sample_tx_clone = Arc::clone(&sample_tx);
    let stream = device.build_input_stream(
        &config,
        move |data: &[f32], _| {
            if let Ok(tx) = sample_tx_clone.lock() {
                let mono: Vec<f32> = if channels == 1 {
                    data.to_vec()
                } else {
                    data.chunks_exact(channels as usize)
                        .map(|ch| ch.iter().sum::<f32>() / channels as f32)
                        .collect()
                };
                let _ = tx.try_send(mono);
            }
        },
        move |err| {
            let _ = err_tx.try_send(err.to_string());
        },
        None,
    )?;

    stream.play()?;

    //bridge samples into AudioFrames and send them
    loop {
        tokio::select! {
            Some(samples) = sample_rx.recv() => {
                //convert f32 samples to raw bytes
                let bytes: Vec<u8> = samples.iter()
                    .flat_map(|s| s.to_le_bytes())
                    .collect();
                let frame = AudioFrame { seq: 0, sample_rate, samples: bytes };
                if frame_tx.send(frame).await.is_err() {
                    break; //receiver dropped
                }
            }
            Some(err) = err_rx.recv() => {
                return Err(err.into());
            }
        }
    }

    Ok(())
}

//fallback for headless systems
async fn capture_from_file(
    frame_tx: mpsc::Sender<AudioFrame>,
) -> Result<(), Box<dyn std::error::Error>> {
    use tokio::fs::File;
    use tokio::io::AsyncReadExt as _;

    let path = AUDIO_FALLBACK_INPUT;
    let mut file = match File::open(path).await {
        Ok(f) => f,
        Err(e) => return Err(Box::new(e) as Box<dyn std::error::Error>),
    };

    let mut seq: u64 = 0;
    let mut buf = vec![0u8; AUDIO_FRAME_SIZE * 4]; //f32 = 4 bytes per sample

    loop {
        let n = file.read(&mut buf).await?;
        if n == 0 { break; }
        let frame = AudioFrame { seq, sample_rate: AUDIO_SAMPLE_RATE, samples: buf[..n].to_vec() };
        seq += 1;
        if frame_tx.send(frame).await.is_err() { break; }
        tokio::time::sleep(tokio::time::Duration::from_millis(20)).await;
    }

    Ok(())
}

fn start_playback() -> std::sync::mpsc::SyncSender<AudioFrame> {
    let (tx, rx) = std::sync::mpsc::sync_channel::<AudioFrame>(64);
    std::thread::spawn(move || {
        let host = cpal::default_host();
        let device = match host.default_output_device() {
            Some(d) => d,
            None => {
                while let Ok(frame) = rx.recv() {
                    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(AUDIO_FALLBACK_OUTPUT) {
                        use std::io::Write;
                        let _ = f.write_all(&frame.samples);
                    }
                }
                return;
            }
        };

        let first_frame = match rx.recv() {
            Ok(f) => f,
            Err(_) => return,
        };
        let incoming_rate = first_frame.sample_rate;

        let config = match device.default_output_config() {
            Ok(c) => StreamConfig::from(c),
            Err(e) => {
                eprintln!("[audio] no output config: {}", e);
                return;
            }
        };
        let output_rate = u32::from(config.sample_rate);
        let channels = config.channels;

        let buf: Arc<Mutex<VecDeque<f32>>> = Arc::new(Mutex::new(VecDeque::new()));
        let buf_fill = Arc::clone(&buf);

        let stream = match device.build_output_stream(
            &config,
            move |data: &mut [f32], _| {
                if let Ok(mut g) = buf_fill.lock() {
                    for frame in data.chunks_mut(channels as usize) {
                        let sample = match g.pop_front() {
                            Some(s) => s,
                            None => 0.0,
                        };
                        for s in frame.iter_mut() { *s = sample; }
                    }
                }
            },
            |err| eprintln!("[audio] playback error: {}", err),
            None,
        ) {
            Ok(s) => s,
            Err(e) => { eprintln!("[audio] stream error: {}", e); return; }
        };
        if stream.play().is_err() { return; }

        let resampled = resample(&first_frame, incoming_rate, output_rate);
        if let Ok(mut g) = buf.lock() { g.extend(resampled); }

        while let Ok(frame) = rx.recv() {
            let incoming = frame.sample_rate;
            let resampled = resample(&frame, incoming, output_rate);
            if let Ok(mut g) = buf.lock() { g.extend(resampled); }
        }
    });
    tx
}

fn resample(frame: &AudioFrame, from_rate: u32, to_rate: u32) -> Vec<f32> {
    let samples: Vec<f32> = frame.samples
        .chunks_exact(4)
        .filter_map(|b| {
            let arr = [b[0], b[1], b[2], b[3]];
            Some(f32::from_le_bytes(arr))
        })
        .collect();

    if from_rate == to_rate {
        return samples;
    }

    let ratio = from_rate as f64 / to_rate as f64;
    let out_len = (samples.len() as f64 / ratio) as usize;
    (0..out_len)
        .map(|i| {
            let src_pos = i as f64 * ratio;
            let src_idx = src_pos as usize;
            let frac = (src_pos - src_idx as f64) as f32;
            let s0 = match samples.get(src_idx) {
                Some(s) => *s,
                None => 0.0,
            };
            let s1 = match samples.get(src_idx + 1) {
                Some(s) => *s,
                None => 0.0,
            };
            s0 + (s1 - s0) * frac
        })
        .collect()
}