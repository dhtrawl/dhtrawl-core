pub mod client;
pub mod error;
pub mod ktable;
pub mod msg;
pub mod responder;
pub mod scrape;
pub mod server;

pub use error::{ErrorCode, KrpcError};
pub use msg::{Msg, MsgArgs, NodeAddr, NodeInfo, RecvMsg, Return};
pub use scrape::ScrapeBloomFilter;

pub const Q_PING: &str = "ping";
pub const Q_FIND_NODE: &str = "find_node";
pub const Q_GET_PEERS: &str = "get_peers";
pub const Q_ANNOUNCE_PEER: &str = "announce_peer";
pub const Q_SAMPLE_INFOHASHES: &str = "sample_infohashes";

pub const Y_QUERY: &str = "q";
pub const Y_RESPONSE: &str = "r";
pub const Y_ERROR: &str = "e";

pub const WANT_NODES: &str = "n4";
pub const WANT_NODES6: &str = "n6";
