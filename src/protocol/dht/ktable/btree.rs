pub type NodeId = [u8; 20];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PutResult {
    Rejected,
    Accepted,
    AlreadyExists,
}

fn get_bit(id: &NodeId, n: usize) -> bool {
    (id[n / 8] >> (7 - (n % 8))) & 1 == 1
}

pub fn xor(a: &NodeId, b: &NodeId) -> NodeId {
    let mut out = [0u8; 20];
    for i in 0..20 {
        out[i] = a[i] ^ b[i];
    }
    out
}

pub fn bits_of(id: &NodeId) -> [bool; 160] {
    let mut out = [false; 160];
    for (i, slot) in out.iter_mut().enumerate() {
        *slot = get_bit(id, i);
    }
    out
}

fn leading_zeros_bits(bits: &[bool]) -> usize {
    bits.iter().position(|b| *b).unwrap_or(bits.len())
}

fn leading_zeros(id: &NodeId) -> usize {
    for (i, byte) in id.iter().enumerate() {
        if *byte != 0 {
            return i * 8 + byte.leading_zeros() as usize;
        }
    }
    160
}

fn bits_cmp(a: &[bool], b: &[bool]) -> i32 {
    let this_pos = leading_zeros_bits(a) + 1;
    let other_pos = leading_zeros_bits(b) + 1;
    if this_pos < other_pos {
        return 1;
    }
    if this_pos > other_pos {
        return -1;
    }
    if this_pos == a.len() {
        return 0;
    }
    bits_cmp(&a[this_pos..], &b[this_pos..])
}

fn append_to_path(path: &[bool], bit: bool) -> Vec<bool> {
    let mut out = Vec::with_capacity(path.len() + 1);
    out.extend_from_slice(path);
    out.push(bit);
    out
}

#[derive(Clone, Debug)]
enum TrieNode {
    Empty {
        path: Vec<bool>,
    },
    Leaf {
        path: Vec<bool>,
        xor: NodeId,
    },
    Branch {
        path: Vec<bool>,
        branches: [Box<TrieNode>; 2],
        counts: [usize; 2],
    },
}

impl TrieNode {
    fn empty(path: Vec<bool>) -> Self {
        TrieNode::Empty { path }
    }

    fn has(&self, xor: &NodeId) -> bool {
        match self {
            TrieNode::Empty { .. } => false,
            TrieNode::Leaf { xor: x, .. } => x == xor,
            TrieNode::Branch { path, branches, .. } => {
                let bit = get_bit(xor, path.len());
                branches[bit as usize].has(xor)
            }
        }
    }

    fn put(self, xor: NodeId) -> (Self, PutResult) {
        match self {
            TrieNode::Empty { path } => (TrieNode::Leaf { path, xor }, PutResult::Accepted),
            TrieNode::Leaf {
                path,
                xor: existing,
            } => {
                if existing == xor {
                    return (
                        TrieNode::Leaf {
                            path,
                            xor: existing,
                        },
                        PutResult::AlreadyExists,
                    );
                }
                let branches = [
                    Box::new(TrieNode::Empty {
                        path: append_to_path(&path, false),
                    }),
                    Box::new(TrieNode::Empty {
                        path: append_to_path(&path, true),
                    }),
                ];
                let init = TrieNode::Branch {
                    path,
                    branches,
                    counts: [0, 0],
                };
                let (init, existing_result) = init.put(existing);
                assert_eq!(existing_result, PutResult::Accepted, "unexpected PutResult");
                init.put(xor)
            }
            TrieNode::Branch {
                path,
                mut branches,
                mut counts,
            } => {
                let bit = get_bit(&xor, path.len()) as usize;
                let branch = std::mem::replace(
                    &mut branches[bit],
                    Box::new(TrieNode::Empty {
                        path: append_to_path(&path, bit == 1),
                    }),
                );
                let (new_branch, result) = branch.put(xor);
                if result == PutResult::Accepted {
                    branches[bit] = Box::new(new_branch);
                    counts[bit] = branches[bit].count();
                } else {
                    branches[bit] = Box::new(new_branch);
                }
                (
                    TrieNode::Branch {
                        path,
                        branches,
                        counts,
                    },
                    result,
                )
            }
        }
    }

    fn remove(self, xor: &NodeId) -> (Self, bool) {
        match self {
            TrieNode::Empty { path } => (TrieNode::Empty { path }, false),
            TrieNode::Leaf {
                path,
                xor: existing,
            } => {
                if existing == *xor {
                    (TrieNode::Empty { path }, true)
                } else {
                    (
                        TrieNode::Leaf {
                            path,
                            xor: existing,
                        },
                        false,
                    )
                }
            }
            TrieNode::Branch {
                path,
                mut branches,
                mut counts,
            } => {
                let bit = get_bit(xor, path.len()) as usize;
                let branch = std::mem::replace(
                    &mut branches[bit],
                    Box::new(TrieNode::Empty {
                        path: append_to_path(&path, bit == 1),
                    }),
                );
                let (new_branch, ok) = branch.remove(xor);
                if ok {
                    let new_count = new_branch.count();
                    let other = 1 - bit;
                    if new_count == 0 {
                        if counts[other] == 0 {
                            return (TrieNode::Empty { path }, true);
                        }
                        if counts[other] == 1 {
                            let all_xors = branches[other].all_xors();
                            assert_eq!(all_xors.len(), 1);
                            return (
                                TrieNode::Leaf {
                                    path,
                                    xor: all_xors[0],
                                },
                                true,
                            );
                        }
                    }
                    branches[bit] = Box::new(new_branch);
                    counts[bit] = new_count;
                    (
                        TrieNode::Branch {
                            path,
                            branches,
                            counts,
                        },
                        true,
                    )
                } else {
                    branches[bit] = Box::new(new_branch);
                    (
                        TrieNode::Branch {
                            path,
                            branches,
                            counts,
                        },
                        false,
                    )
                }
            }
        }
    }

    fn furthest_xor(&self) -> Option<NodeId> {
        match self {
            TrieNode::Empty { .. } => None,
            TrieNode::Leaf { xor, .. } => Some(*xor),
            TrieNode::Branch { branches, .. } => branches[1]
                .furthest_xor()
                .or_else(|| branches[0].furthest_xor()),
        }
    }

    fn all_xors(&self) -> Vec<NodeId> {
        match self {
            TrieNode::Empty { .. } => Vec::new(),
            TrieNode::Leaf { xor, .. } => vec![*xor],
            TrieNode::Branch { branches, .. } => {
                let mut out = branches[0].all_xors();
                out.extend(branches[1].all_xors());
                out
            }
        }
    }

    fn count(&self) -> usize {
        match self {
            TrieNode::Empty { .. } => 0,
            TrieNode::Leaf { .. } => 1,
            TrieNode::Branch { counts, .. } => counts[0] + counts[1],
        }
    }

    fn count_closer_than_subpath(&self, path: &[bool]) -> usize {
        match self {
            TrieNode::Empty { .. } => 0,
            TrieNode::Leaf {
                path: node_path,
                xor,
            } => {
                for (i, bit) in path.iter().enumerate() {
                    if *bit && !get_bit(xor, i + node_path.len()) {
                        return 0;
                    }
                }
                1
            }
            TrieNode::Branch {
                path: _node_path,
                branches,
                counts,
            } => {
                if path.is_empty() {
                    return 0;
                }
                if path.len() == 1 {
                    return match path[0] {
                        false => counts[0],
                        true => counts[0] + counts[1],
                    };
                }
                let bit = path[0] as usize;
                if !path[0] {
                    branches[bit].count_closer_than_subpath(&path[1..])
                } else {
                    counts[0] + branches[bit].count_closer_than_subpath(&path[1..])
                }
            }
        }
    }

    #[allow(dead_code)]
    fn count_at_subpath(&self, path: &[bool]) -> usize {
        match self {
            TrieNode::Empty { .. } => 0,
            TrieNode::Leaf {
                path: node_path,
                xor,
            } => {
                if path
                    .iter()
                    .enumerate()
                    .all(|(i, bit)| get_bit(xor, i + node_path.len()) == *bit)
                {
                    1
                } else {
                    0
                }
            }
            TrieNode::Branch {
                path: _,
                branches,
                counts,
            } => {
                if path.is_empty() {
                    return counts[0] + counts[1];
                }
                branches[path[0] as usize].count_at_subpath(&path[1..])
            }
        }
    }

    fn xors_closest_to_subpath(&self, path: &[bool], count: usize) -> Vec<NodeId> {
        match self {
            TrieNode::Empty { .. } => Vec::new(),
            TrieNode::Leaf { .. } => {
                if count < 1 {
                    return Vec::new();
                }
                self.all_xors()
            }
            TrieNode::Branch { branches, .. } => {
                if count == 0 {
                    return Vec::new();
                }
                let owned;
                let path = if path.is_empty() {
                    owned = vec![false];
                    &owned[..]
                } else {
                    path
                };
                let first_bit = path[0] as usize;
                let mut closest = branches[first_bit].xors_closest_to_subpath(&path[1..], count);
                if closest.len() < count {
                    let remaining = count - closest.len();
                    closest.extend(branches[1 - first_bit].xors_closest_to_subpath(&[], remaining));
                }
                closest
            }
        }
    }
}

#[derive(Clone, Debug)]
pub struct Btree {
    origin: NodeId,
    k: usize,
    splitting_enabled: bool,
    node: TrieNode,
    bucket_counts: [usize; 160],
}

impl Btree {
    pub fn new(origin: NodeId, k: usize, splitting_enabled: bool) -> Self {
        Self {
            origin,
            k,
            splitting_enabled,
            node: TrieNode::empty(Vec::new()),
            bucket_counts: [0; 160],
        }
    }

    fn bucket_of(&self, xor: &NodeId) -> usize {
        leading_zeros(xor)
    }

    pub fn has(&self, id: &NodeId) -> bool {
        let xor = xor(id, &self.origin);
        self.node.has(&xor)
    }

    pub fn can_put(&self, id: &NodeId) -> bool {
        if *id == self.origin {
            return false;
        }
        let xor = xor(id, &self.origin);
        if self.node.has(&xor) {
            return false;
        }
        let bucket = self.bucket_of(&xor);
        if self.bucket_counts[bucket] >= self.k {
            let bits = bits_of(&xor);
            if !self.splitting_enabled || self.node.count_closer_than_subpath(&bits) >= self.k {
                return false;
            }
        }
        true
    }

    pub fn put(&mut self, id: NodeId) -> PutResult {
        if id == self.origin {
            return PutResult::Rejected;
        }
        let xor = xor(&id, &self.origin);
        if self.node.has(&xor) {
            return PutResult::AlreadyExists;
        }
        let bucket = self.bucket_of(&xor);
        if self.bucket_counts[bucket] >= self.k {
            let bits = bits_of(&xor);
            if !self.splitting_enabled || self.node.count_closer_than_subpath(&bits) >= self.k {
                return PutResult::Rejected;
            }
        }
        let node = std::mem::replace(&mut self.node, TrieNode::empty(Vec::new()));
        let (new_node, result) = node.put(xor);
        self.node = new_node;
        if result == PutResult::Accepted {
            self.bucket_counts[bucket] += 1;
        }
        result
    }

    pub fn drop(&mut self, id: NodeId) -> bool {
        let xor = xor(&id, &self.origin);
        let node = std::mem::replace(&mut self.node, TrieNode::empty(Vec::new()));
        let (new_node, ok) = node.remove(&xor);
        self.node = new_node;
        if ok {
            let bucket = self.bucket_of(&xor);
            self.bucket_counts[bucket] = self.bucket_counts[bucket].saturating_sub(1);
        }
        ok
    }

    pub fn count(&self) -> usize {
        self.node.count()
    }

    pub fn full_bucket_count(&self) -> usize {
        self.bucket_counts.iter().filter(|&&c| c >= self.k).count()
    }

    pub fn closest(&self, id: &NodeId, count: usize) -> Vec<NodeId> {
        let target_xor = xor(id, &self.origin);
        let target_bits = bits_of(&target_xor);
        let xors = self.node.xors_closest_to_subpath(&target_bits, count);
        xors.into_iter().map(|x| xor(&x, &self.origin)).collect()
    }

    #[allow(dead_code)]
    pub fn furthest(&self, threshold_id: &NodeId) -> Option<NodeId> {
        let threshold_xor = xor(threshold_id, &self.origin);
        let xor_val = self.node.furthest_xor()?;
        let a = bits_of(&xor_val);
        let b = bits_of(&threshold_xor);
        if bits_cmp(&a, &b) <= 0 {
            return None;
        }
        Some(xor(&xor_val, &self.origin))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEST_K: usize = 4;

    fn parse_binary(str: &str) -> NodeId {
        assert_eq!(str.len() % 8, 0);
        let mut id = [0u8; 20];
        for (i, ch) in str.bytes().enumerate() {
            match ch {
                b'1' => id[i / 8] |= 1 << (7 - (i % 8)),
                b'0' => {}
                _ => panic!("invalid char"),
            }
        }
        id
    }

    fn origin() -> NodeId {
        parse_binary("0000111100000000")
    }

    fn new_test_id(s: &str) -> NodeId {
        xor(&parse_binary(s), &origin())
    }

    fn test_ids() -> Vec<NodeId> {
        [
            "0000000001001000",
            "0000000001001100",
            "0000000001001110",
            "0000000001001111",
            "0000000000110000",
            "0000000000110001",
            "0000000000110010",
            "0000000000110011",
            "1000000000001000",
            "1000000000001001",
            "1000000000001010",
            "1000000000001011",
            "0000000000100100",
            "0000000000100101",
            "0000000000100110",
            "0000000000100111",
            "0000000000110100",
            "0000000000111000",
            "1010000000001000",
            "1010000000001001",
        ]
        .into_iter()
        .map(new_test_id)
        .collect()
    }

    #[test]
    fn simple_without_splitting() {
        let ids = test_ids();
        let mut root = Btree::new(origin(), TEST_K, false);
        assert_eq!(root.put(origin()), PutResult::Rejected);

        for _ in 0..2 {
            for i in 0..12 {
                assert_eq!(root.put(ids[i]), PutResult::Accepted, "i={i}");
                assert!(root.has(&ids[i]));
            }
            for i in 12..20 {
                assert_eq!(root.put(ids[i]), PutResult::Rejected, "i={i}");
            }
            for i in 0..12 {
                assert_eq!(root.put(ids[i]), PutResult::AlreadyExists, "i={i}");
            }
            assert_eq!(root.count(), 12);
            for i in 0..12 {
                assert!(root.drop(ids[i]));
            }
            for i in 12..20 {
                assert!(!root.drop(ids[i]));
            }
            assert_eq!(root.count(), 0);
        }
    }

    #[test]
    fn splitting() {
        let ids = test_ids();
        let mut root = Btree::new(origin(), TEST_K, true);
        for i in 0..16 {
            assert_eq!(root.put(ids[i]), PutResult::Accepted, "i={i}");
        }
        for i in 16..20 {
            assert_eq!(root.put(ids[i]), PutResult::Rejected, "i={i}");
        }
        for i in 0..16 {
            assert!(root.has(&ids[i]));
            assert!(root.drop(ids[i]));
        }
        assert_eq!(root.count(), 0);
    }

    #[test]
    fn closest_order_matches_go() {
        let ids = test_ids();
        let mut root = Btree::new(origin(), TEST_K, true);
        for i in 0..16 {
            assert_eq!(root.put(ids[i]), PutResult::Accepted);
        }
        assert_eq!(
            root.closest(&ids[16], 4),
            vec![ids[4], ids[5], ids[6], ids[7]]
        );
        assert_eq!(
            root.closest(&ids[18], 100),
            vec![
                ids[8], ids[9], ids[10], ids[11], ids[12], ids[13], ids[14], ids[15], ids[4],
                ids[5], ids[6], ids[7], ids[0], ids[1], ids[2], ids[3]
            ]
        );
        assert_eq!(
            root.closest(&ids[16], 100),
            vec![
                ids[4], ids[5], ids[6], ids[7], ids[12], ids[13], ids[14], ids[15], ids[0], ids[1],
                ids[2], ids[3], ids[8], ids[9], ids[10], ids[11]
            ]
        );
    }
}
