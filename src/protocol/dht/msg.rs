use super::error::KrpcError;
use super::scrape::ScrapeBloomFilter;
use crate::protocol::id::Id;
use std::collections::BTreeMap;
use std::fmt;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct NodeAddr {
    pub ip: IpAddr,
    pub port: u16,
}

impl NodeAddr {
    pub fn new(ip: IpAddr, port: u16) -> Self {
        Self { ip, port }
    }

    pub fn from_socket_addr(addr: SocketAddr) -> Self {
        Self {
            ip: addr.ip(),
            port: addr.port(),
        }
    }

    pub fn to_socket_addr(&self) -> SocketAddr {
        SocketAddr::new(self.ip, self.port)
    }

    pub fn encode_binary(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(18);
        self.write_binary(&mut out);
        out
    }

    fn write_binary(&self, out: &mut Vec<u8>) {
        match self.ip {
            IpAddr::V4(ip) => out.extend_from_slice(&ip.octets()),
            IpAddr::V6(ip) => out.extend_from_slice(&ip.octets()),
        }
        out.extend_from_slice(&self.port.to_be_bytes());
    }

    pub fn decode_binary(bytes: &[u8]) -> DhtResult<Self> {
        match bytes.len() {
            6 => {
                let ip = Ipv4Addr::new(bytes[0], bytes[1], bytes[2], bytes[3]);
                let port = u16::from_be_bytes([bytes[4], bytes[5]]);
                Ok(Self {
                    ip: IpAddr::V4(ip),
                    port,
                })
            }
            18 => {
                let mut octets = [0u8; 16];
                octets.copy_from_slice(&bytes[..16]);
                let ip = Ipv6Addr::from(octets);
                let port = u16::from_be_bytes([bytes[16], bytes[17]]);
                Ok(Self {
                    ip: IpAddr::V6(ip),
                    port,
                })
            }
            n => Err(MsgError::InvalidLength(format!(
                "invalid compact node address length: {n}"
            ))),
        }
    }
}

impl fmt::Display for NodeAddr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.ip {
            IpAddr::V4(ip) => write!(f, "{}:{}", ip, self.port),
            IpAddr::V6(ip) => write!(f, "[{}]:{}", ip, self.port),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct NodeInfo {
    pub id: Id,
    pub addr: NodeAddr,
}

impl NodeInfo {
    pub fn encode_binary(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(38);
        out.extend_from_slice(&self.id.0);
        self.addr.write_binary(&mut out);
        out
    }

    pub fn decode_binary(bytes: &[u8]) -> DhtResult<Self> {
        if bytes.len() != 26 && bytes.len() != 38 {
            return Err(MsgError::InvalidLength(format!(
                "invalid node info length: {}",
                bytes.len()
            )));
        }
        let id =
            Id::from_byte_slice(&bytes[..20]).map_err(|e| MsgError::InvalidId(e.to_string()))?;
        let addr = NodeAddr::decode_binary(&bytes[20..])?;
        Ok(Self { id, addr })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BencodeValue {
    Bytes(Vec<u8>),
    Integer(i64),
    List(Vec<BencodeValue>),
    Dict(BTreeMap<Vec<u8>, BencodeValue>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MsgArgs {
    pub id: Id,
    pub info_hash: Option<Id>,
    pub target: Option<Id>,
    pub token: Vec<u8>,
    pub port: Option<i64>,
    pub implied_port: bool,
    pub want: Vec<String>,
    pub noseed: i64,
    pub scrape: i64,
    pub v: Option<BencodeValue>,
    pub seq: Option<i64>,
    pub cas: Option<i64>,
    pub k: Option<[u8; 32]>,
    pub salt: Option<Vec<u8>>,
    pub sig: Option<[u8; 64]>,
}

impl Default for MsgArgs {
    fn default() -> Self {
        Self {
            id: Id::ZERO,
            info_hash: None,
            target: None,
            token: Vec::new(),
            port: None,
            implied_port: false,
            want: Vec::new(),
            noseed: 0,
            scrape: 0,
            v: None,
            seq: None,
            cas: None,
            k: None,
            salt: None,
            sig: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Return {
    pub id: Id,
    pub nodes: Vec<NodeInfo>,
    pub nodes6: Vec<NodeInfo>,
    pub token: Option<Vec<u8>>,
    pub values: Vec<NodeAddr>,
    pub bfsd: Option<ScrapeBloomFilter>,
    pub bfpe: Option<ScrapeBloomFilter>,
    pub interval: Option<i64>,
    pub num: Option<i64>,
    pub samples: Option<Vec<Id>>,
    pub v: Option<BencodeValue>,
    pub k: Option<[u8; 32]>,
    pub sig: Option<[u8; 64]>,
    pub seq: Option<i64>,
}

impl Default for Return {
    fn default() -> Self {
        Self {
            id: Id::ZERO,
            nodes: Vec::new(),
            nodes6: Vec::new(),
            token: None,
            values: Vec::new(),
            bfsd: None,
            bfpe: None,
            interval: None,
            num: None,
            samples: None,
            v: None,
            k: None,
            sig: None,
            seq: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Msg {
    pub q: Option<String>,
    pub a: Option<MsgArgs>,
    pub t: Vec<u8>,
    pub y: String,
    pub r: Option<Return>,
    pub e: Option<KrpcError>,
    pub ip: Option<NodeAddr>,
    pub ro: bool,
    pub v: Option<Vec<u8>>,
}

impl Default for Msg {
    fn default() -> Self {
        Self {
            q: None,
            a: None,
            t: Vec::new(),
            y: String::new(),
            r: None,
            e: None,
            ip: None,
            ro: false,
            v: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecvMsg {
    pub msg: Msg,
    pub from: NodeAddr,
}

impl RecvMsg {
    pub fn announce_port(&self) -> u16 {
        let mut port = self.from.port;
        if let Some(args) = self.msg.a.as_ref() {
            if !args.implied_port {
                if let Some(p) = args.port {
                    if (1..=65535).contains(&p) {
                        port = p as u16;
                    }
                }
            }
        }
        port
    }
}

#[derive(Debug, thiserror::Error)]
pub enum MsgError {
    #[error("bencode error: {0}")]
    Bencode(String),
    #[error("invalid length: {0}")]
    InvalidLength(String),
    #[error("invalid id: {0}")]
    InvalidId(String),
    #[error("unexpected bencode type: {0}")]
    UnexpectedType(String),
    #[error("missing required field: {0}")]
    MissingField(String),
}

type DhtResult<T> = std::result::Result<T, MsgError>;

struct Parser<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Parser<'a> {
    fn new(buf: &'a [u8]) -> Self {
        Self { buf, pos: 0 }
    }

    fn peek(&self) -> Option<u8> {
        self.buf.get(self.pos).copied()
    }

    fn expect(&mut self, byte: u8) -> DhtResult<()> {
        if self.peek() == Some(byte) {
            self.pos += 1;
            Ok(())
        } else {
            Err(MsgError::Bencode(format!(
                "expected '{}' at offset {}",
                byte as char, self.pos
            )))
        }
    }

    fn read_i64(&mut self) -> DhtResult<i64> {
        self.expect(b'i')?;
        let start = self.pos;
        while let Some(&b) = self.buf.get(self.pos) {
            if b == b'e' {
                let s = std::str::from_utf8(&self.buf[start..self.pos])
                    .map_err(|e| MsgError::Bencode(e.to_string()))?;
                self.pos += 1;
                return s
                    .parse::<i64>()
                    .map_err(|e| MsgError::Bencode(e.to_string()));
            }
            if !(b == b'-' || b.is_ascii_digit()) {
                return Err(MsgError::Bencode("invalid integer".to_string()));
            }
            self.pos += 1;
        }
        Err(MsgError::Bencode("unterminated integer".to_string()))
    }

    fn read_bytes(&mut self) -> DhtResult<&'a [u8]> {
        let start = self.pos;
        while let Some(&b) = self.buf.get(self.pos) {
            if b == b':' {
                let s = std::str::from_utf8(&self.buf[start..self.pos])
                    .map_err(|e| MsgError::Bencode(e.to_string()))?;
                let len: usize = s
                    .parse()
                    .map_err(|e: std::num::ParseIntError| MsgError::Bencode(e.to_string()))?;
                self.pos += 1;
                let end = self
                    .pos
                    .checked_add(len)
                    .ok_or_else(|| MsgError::Bencode("length overflow".to_string()))?;
                if end > self.buf.len() {
                    return Err(MsgError::Bencode("string out of bounds".to_string()));
                }
                let out = &self.buf[self.pos..end];
                self.pos = end;
                return Ok(out);
            }
            if !b.is_ascii_digit() {
                return Err(MsgError::Bencode("invalid string length".to_string()));
            }
            self.pos += 1;
        }
        Err(MsgError::Bencode("unterminated string length".to_string()))
    }

    fn read_string(&mut self) -> DhtResult<String> {
        let bytes = self.read_bytes()?;
        String::from_utf8(bytes.to_vec()).map_err(|e| MsgError::UnexpectedType(e.to_string()))
    }

    fn read_id(&mut self) -> DhtResult<Id> {
        let bytes = self.read_bytes()?;
        Id::from_byte_slice(bytes).map_err(|e| MsgError::InvalidId(e.to_string()))
    }

    fn read_fixed<const N: usize>(&mut self, name: &str) -> DhtResult<[u8; N]> {
        let bytes = self.read_bytes()?;
        bytes
            .try_into()
            .map_err(|_| MsgError::InvalidLength(format!("{name} must be {N} bytes")))
    }

    fn skip_value(&mut self, depth: usize) -> DhtResult<()> {
        if depth > 64 {
            return Err(MsgError::Bencode("nesting too deep".to_string()));
        }
        match self.peek() {
            Some(b'i') => {
                self.read_i64()?;
                Ok(())
            }
            Some(b'l') => {
                self.pos += 1;
                while self.peek() != Some(b'e') {
                    if self.peek().is_none() {
                        return Err(MsgError::Bencode("unterminated list".to_string()));
                    }
                    self.skip_value(depth + 1)?;
                }
                self.pos += 1;
                Ok(())
            }
            Some(b'd') => {
                self.pos += 1;
                while self.peek() != Some(b'e') {
                    if self.peek().is_none() {
                        return Err(MsgError::Bencode("unterminated dict".to_string()));
                    }
                    self.read_bytes()?;
                    self.skip_value(depth + 1)?;
                }
                self.pos += 1;
                Ok(())
            }
            Some(b'0'..=b'9') => {
                self.read_bytes()?;
                Ok(())
            }
            Some(other) => Err(MsgError::Bencode(format!(
                "invalid bencode token '{}' at offset {}",
                other as char, self.pos
            ))),
            None => Err(MsgError::Bencode("unexpected end".to_string())),
        }
    }

    fn parse_bencode_value(&mut self, depth: usize) -> DhtResult<BencodeValue> {
        if depth > 64 {
            return Err(MsgError::Bencode("nesting too deep".to_string()));
        }
        match self.peek() {
            Some(b'i') => Ok(BencodeValue::Integer(self.read_i64()?)),
            Some(b'l') => {
                self.pos += 1;
                let mut list = Vec::new();
                while self.peek() != Some(b'e') {
                    if self.peek().is_none() {
                        return Err(MsgError::Bencode("unterminated list".to_string()));
                    }
                    list.push(self.parse_bencode_value(depth + 1)?);
                }
                self.pos += 1;
                Ok(BencodeValue::List(list))
            }
            Some(b'd') => {
                self.pos += 1;
                let mut map = BTreeMap::new();
                while self.peek() != Some(b'e') {
                    if self.peek().is_none() {
                        return Err(MsgError::Bencode("unterminated dict".to_string()));
                    }
                    let key = self.read_bytes()?.to_vec();
                    let value = self.parse_bencode_value(depth + 1)?;
                    map.insert(key, value);
                }
                self.pos += 1;
                Ok(BencodeValue::Dict(map))
            }
            Some(b'0'..=b'9') => Ok(BencodeValue::Bytes(self.read_bytes()?.to_vec())),
            Some(other) => Err(MsgError::Bencode(format!(
                "invalid bencode token '{}' at offset {}",
                other as char, self.pos
            ))),
            None => Err(MsgError::Bencode("unexpected end".to_string())),
        }
    }

    fn parse_args(&mut self) -> DhtResult<MsgArgs> {
        self.expect(b'd')?;
        let mut args = MsgArgs::default();
        while self.peek() != Some(b'e') {
            let key = self.read_bytes()?;
            match key {
                b"id" => args.id = self.read_id()?,
                b"info_hash" => args.info_hash = Some(self.read_id()?),
                b"target" => args.target = Some(self.read_id()?),
                b"token" => args.token = self.read_bytes()?.to_vec(),
                b"port" => args.port = Some(self.read_i64()?),
                b"implied_port" => args.implied_port = self.read_i64()? != 0,
                b"want" => {
                    self.expect(b'l')?;
                    let mut want = Vec::new();
                    while self.peek() != Some(b'e') {
                        want.push(self.read_string()?);
                    }
                    self.pos += 1;
                    args.want = want;
                }
                b"noseed" => args.noseed = self.read_i64()?,
                b"scrape" => args.scrape = self.read_i64()?,
                b"v" => args.v = Some(self.parse_bencode_value(1)?),
                b"seq" => args.seq = Some(self.read_i64()?),
                b"cas" => args.cas = Some(self.read_i64()?),
                b"k" => args.k = Some(self.read_fixed::<32>("k")?),
                b"salt" => args.salt = Some(self.read_bytes()?.to_vec()),
                b"sig" => args.sig = Some(self.read_fixed::<64>("sig")?),
                _ => {
                    self.skip_value(1)?;
                }
            }
        }
        self.pos += 1;
        Ok(args)
    }

    fn parse_return(&mut self) -> DhtResult<Return> {
        self.expect(b'd')?;
        let mut ret = Return::default();
        while self.peek() != Some(b'e') {
            let key = self.read_bytes()?;
            match key {
                b"id" => ret.id = self.read_id()?,
                b"nodes" => {
                    let raw = self.read_bytes()?;
                    ret.nodes = decode_node_slice(raw, 26)?;
                }
                b"nodes6" => {
                    let raw = self.read_bytes()?;
                    ret.nodes6 = decode_node_slice(raw, 38)?;
                }
                b"token" => ret.token = Some(self.read_bytes()?.to_vec()),
                b"values" => {
                    self.expect(b'l')?;
                    let mut values = Vec::new();
                    while self.peek() != Some(b'e') {
                        let raw = self.read_bytes()?;
                        values.push(NodeAddr::decode_binary(raw)?);
                    }
                    self.pos += 1;
                    ret.values = values;
                }
                b"BFsd" => {
                    ret.bfsd = Some(ScrapeBloomFilter::from_bytes(
                        self.read_fixed::<256>("BFsd")?,
                    ));
                }
                b"BFpe" => {
                    ret.bfpe = Some(ScrapeBloomFilter::from_bytes(
                        self.read_fixed::<256>("BFpe")?,
                    ));
                }
                b"interval" => ret.interval = Some(self.read_i64()?),
                b"num" => ret.num = Some(self.read_i64()?),
                b"samples" => {
                    let raw = self.read_bytes()?;
                    if raw.len() % 20 != 0 {
                        return Err(MsgError::InvalidLength(format!(
                            "samples length {} is not a multiple of 20",
                            raw.len()
                        )));
                    }
                    let mut samples = Vec::with_capacity(raw.len() / 20);
                    for chunk in raw.chunks_exact(20) {
                        samples.push(
                            Id::from_byte_slice(chunk)
                                .map_err(|e| MsgError::InvalidId(e.to_string()))?,
                        );
                    }
                    ret.samples = Some(samples);
                }
                b"v" => ret.v = Some(self.parse_bencode_value(1)?),
                b"k" => ret.k = Some(self.read_fixed::<32>("k")?),
                b"sig" => ret.sig = Some(self.read_fixed::<64>("sig")?),
                b"seq" => ret.seq = Some(self.read_i64()?),
                _ => self.skip_value(1)?,
            }
        }
        self.pos += 1;
        Ok(ret)
    }

    fn parse_error(&mut self) -> DhtResult<KrpcError> {
        match self.peek() {
            Some(b'l') => {
                self.pos += 1;
                let code = match self.peek() {
                    Some(b'i') => self.read_i64()?,
                    _ => {
                        return Err(MsgError::UnexpectedType(
                            "error code must be integer".to_string(),
                        ))
                    }
                };
                let msg = match self.peek() {
                    Some(b'0'..=b'9') => self.read_string()?,
                    _ => {
                        return Err(MsgError::UnexpectedType(
                            "error message must be string".to_string(),
                        ))
                    }
                };
                while self.peek() != Some(b'e') {
                    if self.peek().is_none() {
                        return Err(MsgError::Bencode("unterminated error list".to_string()));
                    }
                    self.skip_value(1)?;
                }
                self.pos += 1;
                Ok(KrpcError::new(code, msg))
            }
            Some(b'0'..=b'9') => {
                let msg = self.read_string()?;
                Ok(KrpcError::new(0, msg))
            }
            _ => Err(MsgError::UnexpectedType(
                "unexpected error value".to_string(),
            )),
        }
    }
}

fn decode_node_slice(raw: &[u8], elem_size: usize) -> DhtResult<Vec<NodeInfo>> {
    if raw.len() % elem_size != 0 {
        return Err(MsgError::InvalidLength(format!(
            "compact node length {} is not a multiple of {}",
            raw.len(),
            elem_size
        )));
    }
    let mut nodes = Vec::with_capacity(raw.len() / elem_size);
    for chunk in raw.chunks_exact(elem_size) {
        nodes.push(NodeInfo::decode_binary(chunk)?);
    }
    Ok(nodes)
}

impl Msg {
    pub fn encode(&self) -> DhtResult<Vec<u8>> {
        let mut out = Vec::with_capacity(128);
        self.encode_into(&mut out)?;
        Ok(out)
    }

    pub fn encode_into(&self, out: &mut Vec<u8>) -> DhtResult<()> {
        out.clear();
        let mut w = Writer { out };
        w.byte(b'd');
        if let Some(a) = &self.a {
            w.key(b"a");
            encode_args(&mut w, a);
        }
        if let Some(e) = &self.e {
            w.key(b"e");
            w.byte(b'l');
            w.int(e.code);
            w.bytes(e.msg.as_bytes());
            w.byte(b'e');
        }
        if let Some(ip) = &self.ip {
            if ip.port != 0 || !ip.ip.is_unspecified() {
                w.key(b"ip");
                let mut buf = Vec::with_capacity(18);
                ip.write_binary(&mut buf);
                w.bytes(&buf);
            }
        }
        if let Some(q) = &self.q {
            if !q.is_empty() {
                w.key(b"q");
                w.bytes(q.as_bytes());
            }
        }
        if let Some(r) = &self.r {
            w.key(b"r");
            encode_return(&mut w, r);
        }
        if self.ro {
            w.key(b"ro");
            w.int(1);
        }
        w.key(b"t");
        w.bytes(&self.t);
        if let Some(v) = &self.v {
            w.key(b"v");
            w.bytes(v);
        }
        w.key(b"y");
        w.bytes(self.y.as_bytes());
        w.byte(b'e');
        Ok(())
    }

    pub fn decode(bytes: &[u8]) -> DhtResult<Self> {
        let mut p = Parser::new(bytes);
        p.expect(b'd')?;
        let mut msg = Msg::default();
        while p.peek() != Some(b'e') {
            if p.peek().is_none() {
                return Err(MsgError::Bencode("unterminated message dict".to_string()));
            }
            let key = p.read_bytes()?;
            match key {
                b"q" => msg.q = Some(p.read_string()?),
                b"a" => msg.a = Some(p.parse_args()?),
                b"t" => msg.t = p.read_bytes()?.to_vec(),
                b"y" => msg.y = p.read_string()?,
                b"r" => msg.r = Some(p.parse_return()?),
                b"e" => msg.e = Some(p.parse_error()?),
                b"ip" => msg.ip = Some(NodeAddr::decode_binary(p.read_bytes()?)?),
                b"ro" => msg.ro = p.read_i64()? != 0,
                b"v" => msg.v = Some(p.read_bytes()?.to_vec()),
                _ => p.skip_value(1)?,
            }
        }
        p.pos += 1;
        if p.pos != p.buf.len() {
            return Err(MsgError::Bencode(
                "trailing bytes after bencode object".to_string(),
            ));
        }
        Ok(msg)
    }
}

struct Writer<'a> {
    out: &'a mut Vec<u8>,
}

impl<'a> Writer<'a> {
    fn byte(&mut self, b: u8) {
        self.out.push(b);
    }

    fn key(&mut self, key: &[u8]) {
        self.bytes(key);
    }

    fn int(&mut self, value: i64) {
        self.out.push(b'i');
        self.out.extend_from_slice(value.to_string().as_bytes());
        self.out.push(b'e');
    }

    fn bytes(&mut self, value: &[u8]) {
        self.out
            .extend_from_slice(value.len().to_string().as_bytes());
        self.out.push(b':');
        self.out.extend_from_slice(value);
    }

    fn bencode_value(&mut self, value: &BencodeValue) {
        match value {
            BencodeValue::Bytes(bytes) => self.bytes(bytes),
            BencodeValue::Integer(value) => self.int(*value),
            BencodeValue::List(items) => {
                self.byte(b'l');
                for item in items {
                    self.bencode_value(item);
                }
                self.byte(b'e');
            }
            BencodeValue::Dict(map) => {
                self.byte(b'd');
                for (key, value) in map {
                    self.bytes(key);
                    self.bencode_value(value);
                }
                self.byte(b'e');
            }
        }
    }
}

fn encode_args(w: &mut Writer<'_>, args: &MsgArgs) {
    w.byte(b'd');
    if let Some(cas) = args.cas.filter(|v| *v != 0) {
        w.key(b"cas");
        w.int(cas);
    }
    w.key(b"id");
    w.bytes(&args.id.0);
    if args.implied_port {
        w.key(b"implied_port");
        w.int(1);
    }
    if let Some(ih) = args.info_hash.filter(|v| !v.is_zero()) {
        w.key(b"info_hash");
        w.bytes(&ih.0);
    }
    if let Some(k) = args.k {
        w.key(b"k");
        w.bytes(&k);
    }
    if args.noseed != 0 {
        w.key(b"noseed");
        w.int(args.noseed);
    }
    if let Some(port) = args.port {
        w.key(b"port");
        w.int(port);
    }
    if let Some(salt) = &args.salt {
        if !salt.is_empty() {
            w.key(b"salt");
            w.bytes(salt);
        }
    }
    if args.scrape != 0 {
        w.key(b"scrape");
        w.int(args.scrape);
    }
    if let Some(seq) = args.seq {
        w.key(b"seq");
        w.int(seq);
    }
    if let Some(sig) = args.sig {
        w.key(b"sig");
        w.bytes(&sig);
    }
    if let Some(target) = args.target.filter(|v| !v.is_zero()) {
        w.key(b"target");
        w.bytes(&target.0);
    }
    if !args.token.is_empty() {
        w.key(b"token");
        w.bytes(&args.token);
    }
    if let Some(v) = &args.v {
        w.key(b"v");
        w.bencode_value(v);
    }
    if !args.want.is_empty() {
        w.key(b"want");
        w.byte(b'l');
        for want in &args.want {
            w.bytes(want.as_bytes());
        }
        w.byte(b'e');
    }
    w.byte(b'e');
}

fn encode_return(w: &mut Writer<'_>, ret: &Return) {
    w.byte(b'd');
    if let Some(bf) = &ret.bfpe {
        w.key(b"BFpe");
        w.bytes(&bf.0);
    }
    if let Some(bf) = &ret.bfsd {
        w.key(b"BFsd");
        w.bytes(&bf.0);
    }
    w.key(b"id");
    w.bytes(&ret.id.0);
    if let Some(interval) = ret.interval {
        w.key(b"interval");
        w.int(interval);
    }
    if let Some(k) = ret.k {
        w.key(b"k");
        w.bytes(&k);
    }
    if !ret.nodes.is_empty() {
        w.key(b"nodes");
        let mut raw = Vec::with_capacity(ret.nodes.len() * 26);
        for n in &ret.nodes {
            let ip4 = match n.addr.ip {
                IpAddr::V4(v4) => Some(v4),
                IpAddr::V6(v6) => v6.to_ipv4_mapped(),
            };
            if let Some(v4) = ip4 {
                raw.extend_from_slice(&n.id.0);
                raw.extend_from_slice(&v4.octets());
                raw.extend_from_slice(&n.addr.port.to_be_bytes());
            }
        }
        w.bytes(&raw);
    }
    if !ret.nodes6.is_empty() {
        w.key(b"nodes6");
        let mut raw = Vec::with_capacity(ret.nodes6.len() * 38);
        for n in &ret.nodes6 {
            if let IpAddr::V6(_) = n.addr.ip {
                raw.extend_from_slice(&n.id.0);
                n.addr.write_binary(&mut raw);
            }
        }
        w.bytes(&raw);
    }
    if let Some(num) = ret.num {
        w.key(b"num");
        w.int(num);
    }
    if let Some(samples) = &ret.samples {
        w.key(b"samples");
        let mut raw = Vec::with_capacity(samples.len() * 20);
        for s in samples {
            raw.extend_from_slice(&s.0);
        }
        w.bytes(&raw);
    }
    if let Some(seq) = ret.seq {
        w.key(b"seq");
        w.int(seq);
    }
    if let Some(sig) = ret.sig {
        w.key(b"sig");
        w.bytes(&sig);
    }
    if let Some(token) = &ret.token {
        w.key(b"token");
        w.bytes(token);
    }
    if let Some(v) = &ret.v {
        w.key(b"v");
        w.bencode_value(v);
    }
    if !ret.values.is_empty() {
        w.key(b"values");
        w.byte(b'l');
        let mut buf = Vec::with_capacity(18);
        for value in &ret.values {
            buf.clear();
            value.write_binary(&mut buf);
            w.bytes(&buf);
        }
        w.byte(b'e');
    }
    w.byte(b'e');
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::dht::error::ErrorCode;
    use crate::protocol::dht::{Y_ERROR, Y_QUERY, Y_RESPONSE};
    use std::net::{Ipv4Addr, Ipv6Addr};

    fn roundtrip(msg: Msg, expected: &[u8]) {
        let encoded = msg.encode().unwrap();
        assert_eq!(encoded, expected);
        let decoded = Msg::decode(&encoded).unwrap();
        assert_eq!(decoded, msg);
    }

    #[test]
    fn bep51_and_basic_messages_match_go_vectors() {
        roundtrip(
            Msg {
                y: Y_RESPONSE.to_string(),
                t: b"hello".to_vec(),
                r: Some(Return {
                    id: Id::from_raw_string("hellohellohellohello").unwrap(),
                    interval: Some(420),
                    samples: Some(Vec::new()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            b"d1:rd2:id20:hellohellohellohello8:intervali420e7:samples0:e1:t5:hello1:y1:re",
        );
        roundtrip(Msg::default(), b"d1:t0:1:y0:e");
        roundtrip(
            Msg {
                y: Y_QUERY.to_string(),
                q: Some("ping".to_string()),
                t: b"hi".to_vec(),
                ..Default::default()
            },
            b"d1:q4:ping1:t2:hi1:y1:qe",
        );
        roundtrip(
            Msg {
                y: Y_ERROR.to_string(),
                t: b"42".to_vec(),
                e: Some(KrpcError::new(200, "fuck")),
                ..Default::default()
            },
            b"d1:eli200e4:fucke1:t2:421:y1:ee",
        );
    }

    #[test]
    fn readonly_encoding_matches_go() {
        let encoded = Msg {
            ro: true,
            ..Default::default()
        }
        .encode()
        .unwrap();
        assert_eq!(encoded, b"d2:roi1e1:t0:1:y0:e");
        let encoded_false = Msg::default().encode().unwrap();
        assert_eq!(encoded_false, b"d1:t0:1:y0:e");
        let decoded = Msg::decode(b"d2:roi1ee").unwrap();
        assert!(decoded.ro);
        let decoded_zero = Msg::decode(b"d2:roi0ee").unwrap();
        assert!(!decoded_zero.ro);
    }

    #[test]
    fn compact_nodes_and_values_roundtrip() {
        let node = NodeInfo {
            id: Id::ZERO,
            addr: NodeAddr::new(IpAddr::V4(Ipv4Addr::new(1, 2, 3, 4)), 0x1234),
        };
        let msg = Msg {
            y: Y_RESPONSE.to_string(),
            t: b"\x8c%".to_vec(),
            r: Some(Return {
                nodes: vec![node],
                ..Default::default()
            }),
            ..Default::default()
        };
        let encoded = msg.encode().unwrap();
        let expected = b"d1:rd2:id20:\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x005:nodes26:\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x01\x02\x03\x04\x124e1:t2:\x8c%1:y1:re";
        assert_eq!(encoded, expected);
        assert_eq!(Msg::decode(expected).unwrap(), msg);

        let values_msg = Msg {
            y: Y_RESPONSE.to_string(),
            t: b"\x8c%".to_vec(),
            r: Some(Return {
                values: vec![NodeAddr::new(IpAddr::V4(Ipv4Addr::new(1, 2, 3, 4)), 0x5678)],
                ..Default::default()
            }),
            ..Default::default()
        };
        roundtrip(
            values_msg,
            b"d1:rd2:id20:\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x006:valuesl6:\x01\x02\x03\x04\x56\x78ee1:t2:\x8c%1:y1:re",
        );
    }

    #[test]
    fn bep44_fields_roundtrip() {
        let mut k = [0u8; 32];
        let mut sig = [0u8; 64];
        for (i, b) in k.iter_mut().enumerate() {
            *b = i as u8;
        }
        for (i, b) in sig.iter_mut().enumerate() {
            *b = (i + 1) as u8;
        }
        let msg = Msg {
            a: Some(MsgArgs {
                seq: Some(0),
                k: Some(k),
                sig: Some(sig),
                ..Default::default()
            }),
            ..Default::default()
        };
        let encoded = msg.encode().unwrap();
        assert_eq!(Msg::decode(&encoded).unwrap(), msg);

        let ret_msg = Msg {
            r: Some(Return {
                v: Some(BencodeValue::List(vec![
                    BencodeValue::Bytes(b"tee".to_vec()),
                    BencodeValue::Bytes(b"hee".to_vec()),
                ])),
                seq: Some(0),
                k: Some(k),
                sig: Some(sig),
                ..Default::default()
            }),
            ..Default::default()
        };
        let encoded = ret_msg.encode().unwrap();
        assert_eq!(Msg::decode(&encoded).unwrap(), ret_msg);
    }

    #[test]
    fn rejects_bad_error_and_trailing_bytes() {
        let err = Msg::decode(b"d1:el5:helloe1:t0:1:y1:ee").unwrap_err();
        assert!(matches!(err, MsgError::UnexpectedType(_)));
        assert!(Msg::decode(b"d1:t0:1:y0:eextra").is_err());
    }

    #[test]
    fn bep33_bloom_filter_roundtrips() {
        let msg = Msg {
            r: Some(Return {
                bfsd: Some(ScrapeBloomFilter([1u8; 256])),
                bfpe: Some(ScrapeBloomFilter([2u8; 256])),
                ..Default::default()
            }),
            ..Default::default()
        };
        let encoded = msg.encode().unwrap();
        assert_eq!(Msg::decode(&encoded).unwrap(), msg);
    }

    #[test]
    fn node_info_lengths_are_validated() {
        for len in [0usize, 1, 20, 25, 27, 37, 39] {
            assert!(NodeInfo::decode_binary(&vec![0u8; len]).is_err());
        }
        let v6 = NodeAddr::new(
            IpAddr::V6(Ipv6Addr::new(0x2001, 0xdb8, 0, 0, 0, 0, 0, 1)),
            6881,
        );
        let raw = v6.encode_binary();
        assert_eq!(NodeAddr::decode_binary(&raw).unwrap(), v6);
        assert_eq!(ErrorCode::METHOD_UNKNOWN, 204);
    }
}
