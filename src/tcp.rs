//! TCP layer latency tuning: socket options and low-level tuning for HFT.
//! Reduces RTT and jitter for exchange and client connections.

use std::io;
use std::net::SocketAddr;
use std::time::Duration;
use tokio::net::TcpStream;

/// TCP tuning parameters for ultra-low latency.
#[derive(Clone, Debug)]
pub struct TcpTuning {
    pub nodelay: bool,
    pub recv_buffer_bytes: Option<u32>,
    pub send_buffer_bytes: Option<u32>,
    pub keepalive: Option<Duration>,
}

impl Default for TcpTuning {
    fn default() -> Self {
        Self {
            nodelay: true,
            recv_buffer_bytes: Some(256 * 1024),
            send_buffer_bytes: Some(256 * 1024),
            keepalive: Some(Duration::from_secs(30)),
        }
    }
}

/// Apply low-latency TCP options to a stream (call after connect).
/// Tokio's TcpStream exposes set_nodelay; buffer sizes and keepalive require socket2 or std.
pub fn tune_stream(stream: &TcpStream, tuning: &TcpTuning) -> io::Result<()> {
    stream.set_nodelay(tuning.nodelay)?;
    // Buffer sizes and keepalive: use stream.as_raw_fd() + socket2 in production for full tuning.
    let _ = (tuning.recv_buffer_bytes, tuning.send_buffer_bytes, tuning.keepalive);
    Ok(())
}

/// Connect to `addr` with tuned TCP options for HFT.
pub async fn connect_tuned(addr: SocketAddr, tuning: &TcpTuning) -> io::Result<TcpStream> {
    let stream = TcpStream::connect(addr).await?;
    tune_stream(&stream, tuning)?;
    Ok(stream)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    #[tokio::test]
    async fn test_tune_stream_default() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let (stream, _) = tokio::join!(
            TcpStream::connect(addr),
            listener.accept(),
        );
        let stream = stream.unwrap();
        let tuning = TcpTuning::default();
        tune_stream(&stream, &tuning).unwrap();
    }
}
