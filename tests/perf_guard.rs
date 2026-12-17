use dhtrawl::protocol::dht::ktable::KTable;
use dhtrawl::protocol::dht::msg::{Msg, MsgArgs, NodeAddr, NodeInfo, Return};
use dhtrawl::protocol::dht::{Q_PING, Y_QUERY, Y_RESPONSE};
use dhtrawl::protocol::id::Id;
use dhtrawl::protocol::metainfo::parse_info_dict;
use std::net::{IpAddr, Ipv4Addr};
use std::time::Instant;

fn median_ns(mut samples: Vec<u128>) -> u128 {
    samples.sort_unstable();
    samples[samples.len() / 2]
}

#[test]
fn dht_codec_performance_guard() {
    let ping = Msg {
        q: Some(Q_PING.to_string()),
        a: Some(MsgArgs {
            id: Id([1; 20]),
            ..Default::default()
        }),
        t: vec![0, 1],
        y: Y_QUERY.to_string(),
        ..Default::default()
    };
    let encoded = ping.encode().unwrap();
    let mut decode_samples = Vec::with_capacity(1000);
    for _ in 0..1000 {
        let start = Instant::now();
        let msg = Msg::decode(&encoded).unwrap();
        std::hint::black_box(msg);
        decode_samples.push(start.elapsed().as_nanos());
    }
    let decode = median_ns(decode_samples);
    assert!(decode < 50_000, "DHT decode regression: {decode}ns");

    let response = Msg {
        r: Some(Return {
            id: Id([4; 20]),
            nodes: (0..8u8)
                .map(|i| NodeInfo {
                    id: Id([i; 20]),
                    addr: NodeAddr::new(IpAddr::V4(Ipv4Addr::new(192, 0, 2, i + 1)), 6881),
                })
                .collect(),
            ..Default::default()
        }),
        t: vec![0, 2],
        y: Y_RESPONSE.to_string(),
        ..Default::default()
    };
    let mut out = Vec::with_capacity(512);
    let mut encode_samples = Vec::with_capacity(1000);
    for _ in 0..1000 {
        let start = Instant::now();
        response.encode_into(&mut out).unwrap();
        std::hint::black_box(&out);
        encode_samples.push(start.elapsed().as_nanos());
    }
    let encode = median_ns(encode_samples);
    assert!(encode < 50_000, "DHT encode regression: {encode}ns");
}

#[test]
fn ktable_and_metainfo_performance_guard() {
    let table = KTable::new(Id([1; 20]));
    for i in 0..256u16 {
        let mut bytes = [0u8; 20];
        bytes[0] = (i >> 8) as u8;
        bytes[1] = i as u8;
        table.put_node(
            Id(bytes),
            std::net::SocketAddr::new(
                IpAddr::V4(Ipv4Addr::new(10, 0, (i >> 8) as u8, i as u8)),
                6881,
            ),
            &[],
        );
    }
    let mut samples = Vec::with_capacity(1000);
    for _ in 0..1000 {
        let start = Instant::now();
        let nodes = table.get_closest_nodes(Id([200; 20]));
        std::hint::black_box(nodes);
        samples.push(start.elapsed().as_nanos());
    }
    let closest = median_ns(samples);
    assert!(
        closest < 5_000_000,
        "ktable closest regression: {closest}ns"
    );

    let synthetic = b"d5:filesld6:lengthi1048576e4:pathl5:a.mkveed6:lengthi2097152e4:pathl5:b.mkveee4:name4:test12:piece lengthi262144e6:pieces20:01234567890123456789ee";
    let mut samples = Vec::with_capacity(1000);
    for _ in 0..1000 {
        let start = Instant::now();
        let info = parse_info_dict(synthetic).unwrap();
        std::hint::black_box(info);
        samples.push(start.elapsed().as_nanos());
    }
    let parse = median_ns(samples);
    assert!(parse < 100_000, "metainfo parse regression: {parse}ns");
}
