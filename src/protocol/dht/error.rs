use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KrpcError {
    pub code: i64,
    pub msg: String,
}

impl KrpcError {
    pub fn new(code: i64, msg: impl Into<String>) -> Self {
        Self {
            code,
            msg: msg.into(),
        }
    }
}

impl fmt::Display for KrpcError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "KRPC error {}: {}", self.code, self.msg)
    }
}

impl std::error::Error for KrpcError {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ErrorCode;

impl ErrorCode {
    pub const GENERIC_ERROR: i64 = 201;
    pub const SERVER_ERROR: i64 = 202;
    pub const PROTOCOL_ERROR: i64 = 203;
    pub const METHOD_UNKNOWN: i64 = 204;
    pub const MESSAGE_VALUE_FIELD_TOO_BIG: i64 = 205;
    pub const INVALID_SIGNATURE: i64 = 206;
    pub const SALT_FIELD_TOO_BIG: i64 = 207;
    pub const CAS_HASH_MISMATCHED: i64 = 301;
    pub const SEQUENCE_NUMBER_LESS_THAN_CURRENT: i64 = 302;
}
