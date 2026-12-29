use super::parse_meta_info_bytes;
use crate::protocol::bencode::Bencode;
use crate::protocol::id::Id;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::Semaphore;

const MAX_METADATA_SIZE: usize = 10 * 1024 * 1024;
const METADATA_PIECE_SIZE: usize = 16 * 1024;
const MAX_EXTENSION_MESSAGE_SIZE: usize = METADATA_PIECE_SIZE + 16 * 1024;
const MAX_IGNORED_MESSAGES: usize = 1000;

pub const EXTENSION_ID_DHT: u8 = 0;
pub const EXTENSION_ID_LTEP: u8 = 20;
pub const EXTENSION_ID_FAST: u8 = 2;
pub const EXTENSION_ID_V2: u8 = 7;

#[derive(Clone, Debug)]
pub struct RequesterConfig {
    pub request_timeout: Duration,
    pub max_concurrent_requests: usize,
}

impl Default for RequesterConfig {
    fn default() -> Self {
        Self {
            request_timeout: Duration::from_secs(6),
            max_concurrent_requests: 256,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Response {
    pub peer_id: Id,
    pub peer_extension_bits: [u8; 8],
    pub info: super::Info,
    pub metadata_size: usize,
}

#[derive(Debug, thiserror::Error)]
pub enum RequesterError {
    #[error("invalid peer address")]
    InvalidPeerAddress,
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("request timed out")]
    Timeout,
    #[error("metadata concurrency busy")]
    Busy,
    #[error("invalid handshake response received")]
    InvalidHandshake,
    #[error("peer does not support the extension protocol")]
    NoExtensionProtocol,
    #[error("infohash mismatch")]
    InfoHashMismatch,
    #[error("extension handshake failed: {0}")]
    ExtensionHandshake(String),
    #[error("metadata decode failed: {0}")]
    Metadata(String),
    #[error("peer rejected sending metadataBytes")]
    PeerRejected,
    #[error(transparent)]
    Metainfo(#[from] super::MetainfoError),
}

pub fn new_peer_extension_bits(bits: &[u8]) -> [u8; 8] {
    let mut out = [0u8; 8];
    for bit in bits {
        out[7 - (*bit as usize) / 8] |= 1 << (*bit % 8);
    }
    out
}

pub fn has_extension_bit(bits: &[u8; 8], bit: u8) -> bool {
    bits[7 - (bit as usize) / 8] & (1 << (bit % 8)) != 0
}

#[derive(Clone)]
pub struct MetadataRequester {
    client_id: Id,
    timeout: Duration,
    semaphore: Arc<Semaphore>,
}

impl MetadataRequester {
    pub fn new(config: RequesterConfig) -> Self {
        Self {
            client_id: Id::random_with_client_suffix(),
            timeout: config.request_timeout,
            semaphore: Arc::new(Semaphore::new(config.max_concurrent_requests.max(1))),
        }
    }

    pub fn from_parts(client_id: Id, config: RequesterConfig) -> Self {
        Self {
            client_id,
            timeout: config.request_timeout,
            semaphore: Arc::new(Semaphore::new(config.max_concurrent_requests.max(1))),
        }
    }

    pub fn client_id(&self) -> Id {
        self.client_id
    }

    pub async fn request(
        &self,
        info_hash: Id,
        addr: SocketAddr,
    ) -> Result<Response, RequesterError> {
        self.request_observed(info_hash, addr, false, || {}).await
    }

    pub(crate) async fn request_observed(
        &self,
        info_hash: Id,
        addr: SocketAddr,
        idle_only: bool,
        on_connect: impl FnOnce(),
    ) -> Result<Response, RequesterError> {
        if addr.port() == 0 {
            return Err(RequesterError::InvalidPeerAddress);
        }
        let addr = canonical_peer_addr(addr);
        let permit = if idle_only {
            self.semaphore.try_acquire().map_err(|_| RequesterError::Busy)?
        } else {
            tokio::time::timeout(self.timeout, self.semaphore.acquire())
                .await
                .map_err(|_| RequesterError::Busy)?
                .map_err(|_| RequesterError::Timeout)?
        };
        on_connect();
        let result = tokio::time::timeout(self.timeout, self.request_inner(info_hash, addr))
            .await
            .map_err(|_| RequesterError::Timeout)?;
        drop(permit);
        result
    }

    async fn request_inner(
        &self,
        info_hash: Id,
        addr: SocketAddr,
    ) -> Result<Response, RequesterError> {
        let conn = connect_peer(addr).await?;
        let mut stream = conn;
        let hs_info = bt_handshake(&mut stream, info_hash, self.client_id).await?;
        let (metadata_size, ut_metadata) = ex_handshake(&mut stream).await?;
        request_all_pieces(&mut stream, metadata_size, ut_metadata).await?;
        let pieces = read_all_pieces(&mut stream, metadata_size).await?;
        let metadata_size = pieces.len();
        let info = parse_meta_info_bytes(info_hash, &pieces)?;
        Ok(Response {
            peer_id: hs_info.peer_id,
            peer_extension_bits: hs_info.peer_extension_bits,
            info,
            metadata_size,
        })
    }
}

fn canonical_peer_addr(addr: SocketAddr) -> SocketAddr {
    let ip = match addr.ip() {
        IpAddr::V4(v4) => IpAddr::V4(v4),
        IpAddr::V6(v6) => v6
            .to_ipv4_mapped()
            .map(IpAddr::V4)
            .unwrap_or(IpAddr::V6(v6)),
    };
    SocketAddr::new(ip, addr.port())
}

async fn connect_peer(addr: SocketAddr) -> Result<TcpStream, RequesterError> {
    let conn = tokio::time::timeout(Duration::from_millis(800), TcpStream::connect(addr))
        .await
        .map_err(|_| RequesterError::Timeout)??;
    let _ = conn.set_nodelay(true);
    Ok(conn)
}

struct HandshakeInfo {
    peer_id: Id,
    peer_extension_bits: [u8; 8],
}

async fn bt_handshake<R>(
    rw: &mut R,
    info_hash: Id,
    client_id: Id,
) -> Result<HandshakeInfo, RequesterError>
where
    R: AsyncRead + AsyncWrite + Unpin,
{
    let mut handshake = Vec::with_capacity(68);
    handshake.extend_from_slice(b"\x13BitTorrent protocol");
    let bits = new_peer_extension_bits(&[EXTENSION_ID_DHT, EXTENSION_ID_LTEP]);
    handshake.extend_from_slice(&bits);
    handshake.extend_from_slice(&info_hash.0);
    handshake.extend_from_slice(&client_id.0);
    assert_eq!(handshake.len(), 68);
    rw.write_all(&handshake).await?;

    let mut response = [0u8; 68];
    rw.read_exact(&mut response).await?;
    if &response[..20] != b"\x13BitTorrent protocol" {
        return Err(RequesterError::InvalidHandshake);
    }
    let mut peer_bits = [0u8; 8];
    peer_bits.copy_from_slice(&response[20..28]);
    if !has_extension_bit(&peer_bits, EXTENSION_ID_LTEP) {
        return Err(RequesterError::NoExtensionProtocol);
    }
    let remote_hash =
        Id::from_byte_slice(&response[28..48]).map_err(|_| RequesterError::InvalidHandshake)?;
    if remote_hash != info_hash {
        return Err(RequesterError::InfoHashMismatch);
    }
    let peer_id =
        Id::from_byte_slice(&response[48..68]).map_err(|_| RequesterError::InvalidHandshake)?;
    Ok(HandshakeInfo {
        peer_id,
        peer_extension_bits: peer_bits,
    })
}

async fn ex_handshake<R>(rw: &mut R) -> Result<(usize, u8), RequesterError>
where
    R: AsyncRead + AsyncWrite + Unpin,
{
    rw.write_all(b"\x00\x00\x00\x1a\x14\x00d1:md11:ut_metadatai1eee")
        .await?;
    let mut ignored = 0usize;
    let mut message = Vec::with_capacity(512);
    if !read_ex_message_into(rw, &mut ignored, &mut message).await? {
        return Err(RequesterError::ExtensionHandshake(
            "too many non-extension messages".into(),
        ));
    }
    if message.len() < 2 || message[1] != 0 {
        return Err(RequesterError::ExtensionHandshake(
            "first extension message is not an extension handshake".into(),
        ));
    }
    let (metadata_size, ut_metadata) =
        parse_handshake_dict(&message[2..]).map_err(RequesterError::ExtensionHandshake)?;
    if metadata_size <= 0 || metadata_size as usize >= MAX_METADATA_SIZE {
        return Err(RequesterError::ExtensionHandshake(
            "metadata too big or its size is less than or equal zero".into(),
        ));
    }
    if ut_metadata <= 0 || ut_metadata >= 255 {
        return Err(RequesterError::ExtensionHandshake(
            "ut_metadata is not an uint8".into(),
        ));
    }
    Ok((metadata_size as usize, ut_metadata as u8))
}

fn parse_handshake_dict(bytes: &[u8]) -> Result<(i64, i64), String> {
    let mut c = Bencode::new(bytes);
    c.expect(b'd')?;
    let mut metadata_size = None;
    let mut ut_metadata = None;
    while c.peek() != Some(b'e') {
        if c.peek().is_none() {
            return Err("unterminated extension handshake".into());
        }
        let key = c.read_bytes()?;
        match key {
            b"metadata_size" => metadata_size = Some(c.read_int()?),
            b"m" => {
                c.expect(b'd')?;
                while c.peek() != Some(b'e') {
                    if c.peek().is_none() {
                        return Err("unterminated m dict".into());
                    }
                    let inner_key = c.read_bytes()?;
                    if inner_key == b"ut_metadata" {
                        ut_metadata = Some(c.read_int()?);
                    } else {
                        c.skip_value()?;
                    }
                }
                c.expect(b'e')?;
            }
            _ => c.skip_value()?,
        }
    }
    c.expect(b'e')?;
    let metadata_size = metadata_size.ok_or_else(|| "missing metadata_size".to_string())?;
    let ut_metadata = ut_metadata.ok_or_else(|| "missing ut_metadata".to_string())?;
    Ok((metadata_size, ut_metadata))
}

fn parse_ext_dict(bytes: &[u8]) -> Result<(i64, i64, usize), RequesterError> {
    let mut c = Bencode::new(bytes);
    c.expect(b'd').map_err(RequesterError::Metadata)?;
    let mut msg_type = None;
    let mut piece = None;
    while c.peek() != Some(b'e') {
        if c.peek().is_none() {
            return Err(RequesterError::Metadata(
                "unterminated extension dict".into(),
            ));
        }
        let key = c.read_bytes().map_err(RequesterError::Metadata)?;
        match key {
            b"msg_type" => msg_type = Some(c.read_int().map_err(RequesterError::Metadata)?),
            b"piece" => piece = Some(c.read_int().map_err(RequesterError::Metadata)?),
            _ => c.skip_value().map_err(RequesterError::Metadata)?,
        }
    }
    c.expect(b'e').map_err(RequesterError::Metadata)?;
    let msg_type = msg_type.ok_or_else(|| RequesterError::Metadata("missing msg_type".into()))?;
    let piece = piece.ok_or_else(|| RequesterError::Metadata("missing piece".into()))?;
    Ok((msg_type, piece, c.position()))
}

pub async fn request_all_pieces<W>(
    w: &mut W,
    metadata_size: usize,
    ut_metadata: u8,
) -> Result<(), RequesterError>
where
    W: AsyncWrite + Unpin,
{
    let n_pieces = metadata_size.div_ceil(METADATA_PIECE_SIZE);
    let mut buf = Vec::with_capacity(n_pieces * 32);
    const PREFIX: &[u8] = b"d8:msg_typei0e5:piecei";
    let mut digits = String::with_capacity(8);
    for piece in 0..n_pieces {
        digits.clear();
        digits.push_str(&piece.to_string());
        let ext_len = PREFIX.len() + digits.len() + 2;
        let body_len = 2 + ext_len;
        buf.extend_from_slice(&(body_len as u32).to_be_bytes());
        buf.push(EXTENSION_ID_LTEP);
        buf.push(ut_metadata);
        buf.extend_from_slice(PREFIX);
        buf.extend_from_slice(digits.as_bytes());
        buf.extend_from_slice(b"ee");
    }
    w.write_all(&buf).await?;
    Ok(())
}

pub async fn read_all_pieces<R>(r: &mut R, metadata_size: usize) -> Result<Vec<u8>, RequesterError>
where
    R: AsyncRead + Unpin,
{
    if metadata_size == 0 || metadata_size > MAX_METADATA_SIZE {
        return Err(RequesterError::Metadata("invalid metadata size".into()));
    }
    let num_pieces = metadata_size.div_ceil(METADATA_PIECE_SIZE);
    let mut metadata = vec![0u8; metadata_size];
    let mut received = vec![false; num_pieces];
    let mut received_count = 0usize;
    let mut ignored = 0usize;
    let mut message = Vec::with_capacity(METADATA_PIECE_SIZE + 128);

    while received_count < num_pieces {
        if !read_um_message_into(r, &mut ignored, &mut message).await? {
            return Err(RequesterError::Metadata(
                "too many non-ut_metadata messages".into(),
            ));
        }
        if message.len() < 2 {
            return Err(RequesterError::Metadata(
                "extension message too short".into(),
            ));
        }
        let (msg_type, piece, end) = parse_ext_dict(&message[2..])?;
        if msg_type == 2 {
            return Err(RequesterError::PeerRejected);
        }
        if msg_type != 1 {
            ignored += 1;
            if ignored > MAX_IGNORED_MESSAGES {
                return Err(RequesterError::Metadata(
                    "too many non-data metadata messages".into(),
                ));
            }
            continue;
        }
        if piece < 0 || piece as usize >= num_pieces {
            return Err(RequesterError::Metadata(format!(
                "metadata piece index {piece} out of range [0, {num_pieces})"
            )));
        }
        let piece = piece as usize;
        if received[piece] {
            return Err(RequesterError::Metadata(format!(
                "duplicate metadata piece {piece}"
            )));
        }
        let metadata_piece = &message[2 + end..];
        let start = piece * METADATA_PIECE_SIZE;
        let expected_len = METADATA_PIECE_SIZE.min(metadata_size - start);
        if metadata_piece.len() != expected_len {
            return Err(RequesterError::Metadata(format!(
                "metadata piece {piece} has invalid length {} (expected {expected_len})",
                metadata_piece.len()
            )));
        }
        metadata[start..start + expected_len].copy_from_slice(metadata_piece);
        received[piece] = true;
        received_count += 1;
    }
    Ok(metadata)
}

async fn read_um_message_into<R>(
    r: &mut R,
    ignored: &mut usize,
    out: &mut Vec<u8>,
) -> Result<bool, RequesterError>
where
    R: AsyncRead + Unpin,
{
    loop {
        if *ignored > MAX_IGNORED_MESSAGES {
            return Ok(false);
        }
        if !read_ex_message_into(r, ignored, out).await? {
            return Ok(false);
        }
        if out.len() >= 2 && out[1] == 0x01 {
            return Ok(true);
        }
        *ignored += 1;
    }
}

async fn read_ex_message_into<R>(
    r: &mut R,
    ignored: &mut usize,
    out: &mut Vec<u8>,
) -> Result<bool, RequesterError>
where
    R: AsyncRead + Unpin,
{
    loop {
        if *ignored > MAX_IGNORED_MESSAGES {
            return Ok(false);
        }
        if read_message_into(r, out).await? && out.len() >= 2 {
            return Ok(true);
        }
        *ignored += 1;
    }
}

async fn read_message_into<R>(r: &mut R, out: &mut Vec<u8>) -> Result<bool, RequesterError>
where
    R: AsyncRead + Unpin,
{
    let mut len_bytes = [0u8; 4];
    r.read_exact(&mut len_bytes).await?;
    let length = u32::from_be_bytes(len_bytes) as usize;
    if length == 0 {
        return Ok(false);
    }
    if length > MAX_METADATA_SIZE {
        return Err(RequesterError::Metadata(
            "message is longer than max allowed metadata size".into(),
        ));
    }
    let mut msg_id = [0u8; 1];
    r.read_exact(&mut msg_id).await?;
    if msg_id[0] != EXTENSION_ID_LTEP {
        if length > 1 {
            let mut remaining = length - 1;
            let mut scratch = [0u8; 4096];
            while remaining > 0 {
                let take = remaining.min(scratch.len());
                r.read_exact(&mut scratch[..take]).await?;
                remaining -= take;
            }
        }
        return Ok(false);
    }
    if length > MAX_EXTENSION_MESSAGE_SIZE {
        return Err(RequesterError::Metadata(
            "extension message exceeds maximum allowed size".into(),
        ));
    }
    out.clear();
    out.resize(length, 0);
    out[0] = msg_id[0];
    if length > 1 {
        r.read_exact(&mut out[1..]).await?;
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bendy::value::Value;
    use sha1::{Digest, Sha1};
    use tokio::net::TcpListener;

    #[tokio::test]
    async fn trial_cannot_wait_for_a_permit_or_count_busy_as_attempted() {
        let requester = MetadataRequester::new(RequesterConfig {
            max_concurrent_requests: 1,
            ..Default::default()
        });
        let _permit = requester.semaphore.acquire().await.unwrap();
        let result = requester.request_observed(
            Id::ZERO, "127.0.0.1:1".parse().unwrap(), true, || panic!("no permit")
        ).await;
        assert!(matches!(result, Err(RequesterError::Busy)));
    }

    fn encode_metadata_frame(msg_type: i64, piece: i64, payload: &[u8]) -> Vec<u8> {
        let mut dict = std::collections::BTreeMap::new();
        dict.insert(
            std::borrow::Cow::Borrowed(b"msg_type".as_slice()),
            Value::Integer(msg_type),
        );
        dict.insert(
            std::borrow::Cow::Borrowed(b"piece".as_slice()),
            Value::Integer(piece),
        );
        let mut enc = bendy::encoding::Encoder::new();
        enc.emit(&Value::Dict(dict)).unwrap();
        let header = enc.get_output().unwrap();
        let body_len = 2 + header.len() + payload.len();
        let mut buf = Vec::with_capacity(4 + body_len);
        buf.extend_from_slice(&(body_len as u32).to_be_bytes());
        buf.push(EXTENSION_ID_LTEP);
        buf.push(0x01);
        buf.extend_from_slice(&header);
        buf.extend_from_slice(payload);
        buf
    }

    fn test_info_bytes() -> Vec<u8> {
        b"d6:lengthi12345e4:name8:test.bin12:piece lengthi16384e6:pieces20:01234567890123456789ee"
            .to_vec()
    }

    #[tokio::test]
    async fn read_all_pieces_validation_matches_go() {
        let piece0 = vec![b'a'; METADATA_PIECE_SIZE];
        let piece1 = vec![b'b'; 123];
        let total = piece0.len() + piece1.len();

        let mut stream = Vec::new();
        stream.extend(encode_metadata_frame(1, 1, &piece1));
        stream.extend(encode_metadata_frame(1, 0, &piece0));
        let mut cursor = std::io::Cursor::new(stream);
        let got = read_all_pieces(&mut cursor, total).await.unwrap();
        let mut expected = piece0.clone();
        expected.extend_from_slice(&piece1);
        assert_eq!(got, expected);

        let cases: Vec<(Vec<u8>, &str)> = vec![
            (encode_metadata_frame(1, -1, &piece0), "out of range"),
            (encode_metadata_frame(1, 99, &piece0), "out of range"),
            (
                {
                    let mut s = encode_metadata_frame(1, 0, &piece0);
                    s.extend(encode_metadata_frame(1, 0, &piece0));
                    s
                },
                "duplicate metadata piece",
            ),
            (encode_metadata_frame(1, 0, b"short"), "invalid length"),
            (encode_metadata_frame(2, 0, b""), "rejected"),
        ];
        for (bytes, expected_err) in cases {
            let mut cursor = std::io::Cursor::new(bytes);
            let err = read_all_pieces(&mut cursor, total).await.unwrap_err();
            assert!(
                err.to_string().contains(expected_err),
                "expected {expected_err:?}, got {err}"
            );
        }
    }

    #[test]
    fn rejects_invalid_peer_addr() {
        let requester = MetadataRequester::new(RequesterConfig::default());
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let err = rt
            .block_on(requester.request(Id::random(), "127.0.0.1:0".parse().unwrap()))
            .unwrap_err();
        assert!(matches!(err, RequesterError::InvalidPeerAddress));
    }

    #[tokio::test]
    async fn end_to_end_metadata_fetch() {
        let info_bytes = test_info_bytes();
        let mut hasher = Sha1::new();
        hasher.update(&info_bytes);
        let info_hash = Id(hasher.finalize().into());
        let peer_id = Id([0x42; 20]);

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let metadata = info_bytes.clone();
        let peer_handle = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut hs = [0u8; 68];
            stream.read_exact(&mut hs).await.unwrap();
            assert_eq!(&hs[..20], b"\x13BitTorrent protocol");
            assert_eq!(&hs[28..48], &info_hash.0);

            let mut response = Vec::with_capacity(68);
            response.extend_from_slice(b"\x13BitTorrent protocol");
            let bits = new_peer_extension_bits(&[EXTENSION_ID_DHT, EXTENSION_ID_LTEP]);
            response.extend_from_slice(&bits);
            response.extend_from_slice(&info_hash.0);
            response.extend_from_slice(&peer_id.0);
            stream.write_all(&response).await.unwrap();

            // Read client's extension handshake frame.
            let mut len = [0u8; 4];
            stream.read_exact(&mut len).await.unwrap();
            let mut body = vec![0u8; u32::from_be_bytes(len) as usize];
            stream.read_exact(&mut body).await.unwrap();
            assert_eq!(body[0], EXTENSION_ID_LTEP);
            assert_eq!(body[1], 0);

            // Send extension handshake.
            let mut dict = std::collections::BTreeMap::new();
            let mut m = std::collections::BTreeMap::new();
            m.insert(
                std::borrow::Cow::Borrowed(b"ut_metadata".as_slice()),
                Value::Integer(1),
            );
            dict.insert(std::borrow::Cow::Borrowed(b"m".as_slice()), Value::Dict(m));
            dict.insert(
                std::borrow::Cow::Borrowed(b"metadata_size".as_slice()),
                Value::Integer(metadata.len() as i64),
            );
            let mut enc = bendy::encoding::Encoder::new();
            enc.emit(&Value::Dict(dict)).unwrap();
            let payload = enc.get_output().unwrap();
            let body_len = 2 + payload.len();
            let mut frame = Vec::new();
            frame.extend_from_slice(&(body_len as u32).to_be_bytes());
            frame.push(EXTENSION_ID_LTEP);
            frame.push(0);
            frame.extend_from_slice(&payload);
            stream.write_all(&frame).await.unwrap();

            let n_pieces = metadata.len().div_ceil(METADATA_PIECE_SIZE);
            for _ in 0..n_pieces {
                let mut len = [0u8; 4];
                stream.read_exact(&mut len).await.unwrap();
                let mut body = vec![0u8; u32::from_be_bytes(len) as usize];
                stream.read_exact(&mut body).await.unwrap();
            }
            for (piece, chunk) in metadata.chunks(METADATA_PIECE_SIZE).enumerate() {
                let frame = encode_metadata_frame(1, piece as i64, chunk);
                stream.write_all(&frame).await.unwrap();
            }
        });

        let requester = MetadataRequester::new(RequesterConfig {
            request_timeout: Duration::from_secs(5),
            max_concurrent_requests: 4,
        });
        let res = requester.request(info_hash, addr).await.unwrap();
        assert_eq!(res.peer_id, peer_id);
        assert_eq!(res.info.name, "test.bin");
        assert_eq!(res.info.total_length(), 12345);
        peer_handle.await.unwrap();
    }
}
