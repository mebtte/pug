use tokio::io::{self, AsyncRead, AsyncReadExt};

const LIMIT: usize = 32 * 1024;
const TRUNCATED: &str = "\n[输出已截断]";

pub(super) async fn drain(
    mut reader: impl AsyncRead + Unpin,
    bytes: &mut Vec<u8>,
) -> io::Result<()> {
    // Keep one extra byte to distinguish an exactly full log from a truncated
    // one. Keep draining after that so a noisy script can still finish.
    let mut buffer = [0u8; 8192];
    loop {
        let count = reader.read(&mut buffer).await?;
        if count == 0 {
            return Ok(());
        }
        bytes.extend_from_slice(&buffer[..count.min(LIMIT + 1 - bytes.len())]);
    }
}

pub(super) fn text(bytes: Vec<u8>) -> String {
    let mut output = String::from_utf8_lossy(&bytes).into_owned();
    if output.len() > LIMIT {
        output.truncate(output.floor_char_boundary(LIMIT - TRUNCATED.len()));
        output.push_str(TRUNCATED);
    }
    output
}
