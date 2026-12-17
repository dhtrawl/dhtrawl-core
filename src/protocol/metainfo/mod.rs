pub mod banning;
pub mod requester;

use crate::protocol::bencode::Bencode;
use crate::protocol::id::Id;
use bendy::value::Value;
use sha1::{Digest, Sha1};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileInfo {
    pub length: i64,
    pub path: Vec<String>,
    pub attr: Option<String>,
}

impl FileInfo {
    pub fn display_path(&self, info: &Info) -> String {
        let mut parts = vec![info.name.clone()];
        parts.extend(self.path.iter().cloned());
        parts.join("/")
    }

    pub fn best_path(&self) -> &[String] {
        &self.path
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Info {
    pub name: String,
    pub length: i64,
    pub files: Vec<FileInfo>,
    pub piece_length: i64,
    pub pieces: Vec<u8>,
    pub private: Option<bool>,
    pub meta_version: Option<i64>,
    pub file_tree: Option<BTreeMap<String, Value<'static>>>,
}

impl Info {
    pub fn best_name(&self) -> &str {
        &self.name
    }

    pub fn total_length(&self) -> i64 {
        if self.files.is_empty() {
            self.length
        } else {
            self.files.iter().map(|f| f.length).sum()
        }
    }

    pub fn is_padding_file(&self, file: &FileInfo) -> bool {
        is_padding_file(file, self)
    }
}

pub fn is_padding_file(file: &FileInfo, info: &Info) -> bool {
    if file
        .attr
        .as_deref()
        .map(|a| a.contains('p'))
        .unwrap_or(false)
    {
        return true;
    }
    let segments = file.best_path();
    if let Some(last) = segments.last() {
        if last.starts_with("_____padding_file_") {
            return true;
        }
    }
    if segments.len() > 1 {
        for i in 0..segments.len() - 1 {
            if segments[i] != ".pad" {
                continue;
            }
            if let Ok(size) = segments[i + 1].parse::<i64>() {
                if size == file.length {
                    return true;
                }
            }
        }
    }
    let _ = info;
    false
}

#[derive(Debug, thiserror::Error)]
pub enum MetainfoError {
    #[error("info bytes have wrong hash")]
    WrongHash,
    #[error("bencode decode failed: {0}")]
    Bencode(String),
    #[error("invalid metainfo: {0}")]
    Invalid(String),
}

pub fn parse_meta_info_bytes(info_hash: Id, bytes: &[u8]) -> Result<Info, MetainfoError> {
    let mut hasher = Sha1::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    if &digest[..] != info_hash.bytes() {
        return Err(MetainfoError::WrongHash);
    }
    parse_info_dict(bytes)
}

pub fn parse_info_dict(bytes: &[u8]) -> Result<Info, MetainfoError> {
    let mut c = Bencode::new(bytes);
    c.expect(b'd').map_err(MetainfoError::Bencode)?;
    let mut info = Info::default();
    while c.peek() != Some(b'e') {
        if c.peek().is_none() {
            return Err(MetainfoError::Bencode(
                "unterminated info dictionary".to_string(),
            ));
        }
        let key = c.read_bytes().map_err(MetainfoError::Bencode)?;
        match key {
            b"name" => {
                info.name =
                    String::from_utf8(c.read_bytes().map_err(MetainfoError::Bencode)?.to_vec())
                        .unwrap_or_default();
            }
            b"length" => info.length = c.read_int().map_err(MetainfoError::Bencode)?,
            b"piece length" => {
                info.piece_length = c.read_int().map_err(MetainfoError::Bencode)?;
            }
            b"pieces" => {
                info.pieces = c.read_bytes().map_err(MetainfoError::Bencode)?.to_vec();
            }
            b"private" => {
                info.private = Some(c.read_int().map_err(MetainfoError::Bencode)? != 0);
            }
            b"meta version" => {
                info.meta_version = Some(c.read_int().map_err(MetainfoError::Bencode)?);
            }
            b"files" => {
                c.expect(b'l').map_err(MetainfoError::Bencode)?;
                while c.peek() != Some(b'e') {
                    if c.peek().is_none() {
                        return Err(MetainfoError::Bencode(
                            "unterminated files list".to_string(),
                        ));
                    }
                    c.expect(b'd').map_err(MetainfoError::Bencode)?;
                    let mut file = FileInfo::default();
                    while c.peek() != Some(b'e') {
                        if c.peek().is_none() {
                            return Err(MetainfoError::Bencode(
                                "unterminated file dict".to_string(),
                            ));
                        }
                        let file_key = c.read_bytes().map_err(MetainfoError::Bencode)?;
                        match file_key {
                            b"length" => {
                                file.length = c.read_int().map_err(MetainfoError::Bencode)?
                            }
                            b"path" => {
                                c.expect(b'l').map_err(MetainfoError::Bencode)?;
                                while c.peek() != Some(b'e') {
                                    let seg = c.read_bytes().map_err(MetainfoError::Bencode)?;
                                    file.path.push(String::from_utf8_lossy(seg).into_owned());
                                }
                                c.expect(b'e').map_err(MetainfoError::Bencode)?;
                            }
                            b"attr" => {
                                let attr = c.read_bytes().map_err(MetainfoError::Bencode)?;
                                file.attr = Some(String::from_utf8_lossy(attr).into_owned());
                            }
                            _ => c.skip_value().map_err(MetainfoError::Bencode)?,
                        }
                    }
                    c.expect(b'e').map_err(MetainfoError::Bencode)?;
                    info.files.push(file);
                }
                c.expect(b'e').map_err(MetainfoError::Bencode)?;
            }
            _ => c.skip_value().map_err(MetainfoError::Bencode)?,
        }
    }
    c.expect(b'e').map_err(MetainfoError::Bencode)?;
    info.file_tree = None;
    Ok(info)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_padding_files() {
        let info = Info::default();
        assert!(is_padding_file(
            &FileInfo {
                attr: Some("p".to_string()),
                ..Default::default()
            },
            &info
        ));
        assert!(is_padding_file(
            &FileInfo {
                path: vec!["_____padding_file_0".to_string()],
                ..Default::default()
            },
            &info
        ));
        assert!(is_padding_file(
            &FileInfo {
                path: vec![".pad".to_string(), "123".to_string()],
                length: 123,
                ..Default::default()
            },
            &info
        ));
        assert!(!is_padding_file(
            &FileInfo {
                path: vec![".pad".to_string(), "123".to_string()],
                length: 124,
                ..Default::default()
            },
            &info
        ));
    }

    #[test]
    fn parse_v1_info_dict_and_verify_hash() {
        let info_bytes = b"d6:lengthi12345e4:name8:test.bin12:piece lengthi16384e6:pieces20:01234567890123456789ee";
        let mut hasher = Sha1::new();
        hasher.update(info_bytes);
        let digest: [u8; 20] = hasher.finalize().into();
        let info = parse_meta_info_bytes(Id(digest), info_bytes).unwrap();
        assert_eq!(info.name, "test.bin");
        assert_eq!(info.total_length(), 12345);
        assert_eq!(info.piece_length, 16384);

        let mut wrong = digest;
        wrong[0] ^= 1;
        assert!(matches!(
            parse_meta_info_bytes(Id(wrong), info_bytes),
            Err(MetainfoError::WrongHash)
        ));
    }
}
