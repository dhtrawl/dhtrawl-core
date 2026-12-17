pub struct Bencode<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Bencode<'a> {
    pub fn new(buf: &'a [u8]) -> Self {
        Self { buf, pos: 0 }
    }

    pub fn position(&self) -> usize {
        self.pos
    }

    pub fn remaining(&self) -> &'a [u8] {
        &self.buf[self.pos..]
    }

    pub fn peek(&self) -> Option<u8> {
        self.buf.get(self.pos).copied()
    }

    pub fn expect(&mut self, byte: u8) -> Result<(), String> {
        if self.peek() == Some(byte) {
            self.pos += 1;
            Ok(())
        } else {
            Err(format!(
                "expected '{}' at offset {}",
                byte as char, self.pos
            ))
        }
    }

    pub fn read_int(&mut self) -> Result<i64, String> {
        self.expect(b'i')?;
        let start = self.pos;
        while let Some(&b) = self.buf.get(self.pos) {
            if b == b'e' {
                let s =
                    std::str::from_utf8(&self.buf[start..self.pos]).map_err(|e| e.to_string())?;
                self.pos += 1;
                return s.parse::<i64>().map_err(|e| e.to_string());
            }
            if !(b == b'-' || b.is_ascii_digit()) {
                return Err("invalid bencode integer".to_string());
            }
            self.pos += 1;
        }
        Err("unterminated bencode integer".to_string())
    }

    pub fn read_bytes(&mut self) -> Result<&'a [u8], String> {
        let start = self.pos;
        while let Some(&b) = self.buf.get(self.pos) {
            if b == b':' {
                let s =
                    std::str::from_utf8(&self.buf[start..self.pos]).map_err(|e| e.to_string())?;
                let len: usize = s
                    .parse()
                    .map_err(|e: std::num::ParseIntError| e.to_string())?;
                self.pos += 1;
                let end = self
                    .pos
                    .checked_add(len)
                    .ok_or_else(|| "bencode length overflow".to_string())?;
                if end > self.buf.len() {
                    return Err("bencode string out of bounds".to_string());
                }
                let out = &self.buf[self.pos..end];
                self.pos = end;
                return Ok(out);
            }
            if !b.is_ascii_digit() {
                return Err("invalid bencode string length".to_string());
            }
            self.pos += 1;
        }
        Err("unterminated bencode string length".to_string())
    }

    pub fn read_string(&mut self) -> Result<String, String> {
        let bytes = self.read_bytes()?;
        String::from_utf8(bytes.to_vec()).map_err(|e| e.to_string())
    }

    pub fn skip_value(&mut self) -> Result<(), String> {
        self.skip_depth(0)
    }

    fn skip_depth(&mut self, depth: usize) -> Result<(), String> {
        if depth > 64 {
            return Err("bencode nesting too deep".to_string());
        }
        match self.peek() {
            Some(b'i') => {
                self.read_int()?;
                Ok(())
            }
            Some(b'l') => {
                self.pos += 1;
                while self.peek() != Some(b'e') {
                    if self.peek().is_none() {
                        return Err("unterminated bencode list".to_string());
                    }
                    self.skip_depth(depth + 1)?;
                }
                self.pos += 1;
                Ok(())
            }
            Some(b'd') => {
                self.pos += 1;
                while self.peek() != Some(b'e') {
                    if self.peek().is_none() {
                        return Err("unterminated bencode dict".to_string());
                    }
                    self.read_bytes()?;
                    self.skip_depth(depth + 1)?;
                }
                self.pos += 1;
                Ok(())
            }
            Some(b'0'..=b'9') => {
                self.read_bytes()?;
                Ok(())
            }
            Some(other) => Err(format!("invalid bencode token: {other}")),
            None => Err("unexpected end of bencode input".to_string()),
        }
    }
}

pub fn prefix_len(bytes: &[u8]) -> Result<usize, String> {
    let mut cursor = Bencode::new(bytes);
    cursor.skip_value()?;
    Ok(cursor.position())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_prefix_lengths() {
        let cases: &[(&[u8], usize)] = &[
            (b"i123e", 5),
            (b"5:hello", 7),
            (b"l5:hello3:byee", 14),
            (b"d8:msg_typei1e5:piecei0ee", 25),
        ];
        for (input, expected) in cases {
            assert_eq!(prefix_len(input).unwrap(), *expected, "input={input:?}");
        }
        assert!(prefix_len(b"d3:foo").is_err());
    }

    #[test]
    fn cursor_reads_borrowed_bytes_and_ints() {
        let input = b"d1:ai42e1:b3:xyz1:c7:payload";
        let mut c = Bencode::new(input);
        assert_eq!(c.peek(), Some(b'd'));
        c.expect(b'd').unwrap();
        assert_eq!(c.read_bytes().unwrap(), b"a");
        assert_eq!(c.read_int().unwrap(), 42);
        assert_eq!(c.read_bytes().unwrap(), b"b");
        assert_eq!(c.read_bytes().unwrap(), b"xyz");
        assert_eq!(c.read_bytes().unwrap(), b"c");
        let payload = c.read_bytes().unwrap();
        assert_eq!(payload, b"payload");
        assert_eq!(payload.as_ptr(), input[21..].as_ptr());
    }
}
