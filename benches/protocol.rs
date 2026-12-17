use criterion::{black_box, criterion_group, criterion_main, BenchmarkId, Criterion, Throughput};
use dhtrawl::protocol::dht::ktable::{HashPeer, KTable, NodeOption};
use dhtrawl::protocol::dht::msg::{Msg, MsgArgs, NodeAddr, NodeInfo, Return};
use dhtrawl::protocol::dht::{Q_FIND_NODE, Q_PING, Y_QUERY, Y_RESPONSE};
use dhtrawl::protocol::id::Id;
use dhtrawl::protocol::metainfo::parse_info_dict;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};

fn sample_id(byte: u8) -> Id {
    Id([byte; 20])
}

fn ping_query() -> Msg {
    Msg {
        q: Some(Q_PING.to_string()),
        a: Some(MsgArgs {
            id: sample_id(1),
            ..Default::default()
        }),
        t: vec![0, 1],
        y: Y_QUERY.to_string(),
        ..Default::default()
    }
}

fn find_node_query() -> Msg {
    Msg {
        q: Some(Q_FIND_NODE.to_string()),
        a: Some(MsgArgs {
            id: sample_id(2),
            target: Some(sample_id(3)),
            want: vec!["n4".to_string(), "n6".to_string()],
            ..Default::default()
        }),
        t: vec![0, 2],
        y: Y_QUERY.to_string(),
        ..Default::default()
    }
}

fn sample_nodes(count: u8, v6: bool) -> Vec<NodeInfo> {
    (0..count)
        .map(|i| NodeInfo {
            id: sample_id(i + 10),
            addr: if v6 {
                NodeAddr::new(
                    IpAddr::V6(std::net::Ipv6Addr::new(
                        0x2001, 0xdb8, 0, 0, 0, 0, 0, i as u16,
                    )),
                    6881,
                )
            } else {
                NodeAddr::new(IpAddr::V4(Ipv4Addr::new(192, 0, 2, i + 1)), 6881)
            },
        })
        .collect()
}

fn find_node_response() -> Msg {
    Msg {
        r: Some(Return {
            id: sample_id(4),
            nodes: sample_nodes(8, false),
            nodes6: sample_nodes(2, true),
            ..Default::default()
        }),
        t: vec![0, 2],
        y: Y_RESPONSE.to_string(),
        ..Default::default()
    }
}

fn get_peers_response() -> Msg {
    Msg {
        r: Some(Return {
            id: sample_id(5),
            token: Some(vec![7; 16]),
            nodes: sample_nodes(8, false),
            values: (0..20u8)
                .map(|i| NodeAddr::new(IpAddr::V4(Ipv4Addr::new(198, 51, 100, i + 1)), 51413))
                .collect(),
            ..Default::default()
        }),
        t: vec![0, 3],
        y: Y_RESPONSE.to_string(),
        ..Default::default()
    }
}

fn sample_infohashes_response() -> Msg {
    Msg {
        r: Some(Return {
            id: sample_id(6),
            interval: Some(120),
            num: Some(1024),
            samples: Some((0..20u8).map(sample_id).collect()),
            nodes: sample_nodes(8, false),
            ..Default::default()
        }),
        t: vec![0, 4],
        y: Y_RESPONSE.to_string(),
        ..Default::default()
    }
}

fn bench_codec(c: &mut Criterion) {
    let cases: Vec<(&str, Vec<u8>)> = vec![
        ("ping_query", ping_query().encode().unwrap()),
        ("find_node_query", find_node_query().encode().unwrap()),
        ("find_node_response", find_node_response().encode().unwrap()),
        ("get_peers_response", get_peers_response().encode().unwrap()),
        (
            "sample_infohashes_response",
            sample_infohashes_response().encode().unwrap(),
        ),
    ];

    let mut decode_group = c.benchmark_group("dht_decode");
    for (name, bytes) in &cases {
        decode_group.throughput(Throughput::Bytes(bytes.len() as u64));
        decode_group.bench_with_input(BenchmarkId::from_parameter(*name), bytes, |b, input| {
            b.iter(|| {
                let msg = Msg::decode(black_box(input)).unwrap();
                black_box(msg)
            });
        });
    }
    decode_group.finish();

    let mut encode_group = c.benchmark_group("dht_encode");
    let messages: Vec<(&str, Msg)> = vec![
        ("ping_query", ping_query()),
        ("find_node_query", find_node_query()),
        ("find_node_response", find_node_response()),
        ("get_peers_response", get_peers_response()),
        ("sample_infohashes_response", sample_infohashes_response()),
    ];
    for (name, msg) in &messages {
        encode_group.bench_function(BenchmarkId::from_parameter(*name), |b| {
            let mut out = Vec::with_capacity(512);
            b.iter(|| {
                msg.encode_into(black_box(&mut out)).unwrap();
                black_box(out.len())
            });
        });
    }
    encode_group.finish();
}

fn bench_ktable(c: &mut Criterion) {
    let mut group = c.benchmark_group("ktable");
    let nodes: Vec<(Id, SocketAddr)> = (0..512u16)
        .map(|i| {
            let mut bytes = [0u8; 20];
            bytes[0] = (i >> 8) as u8;
            bytes[1] = i as u8;
            bytes[19] = 0x55;
            (
                Id(bytes),
                SocketAddr::new(
                    IpAddr::V4(Ipv4Addr::new(10, 0, (i >> 8) as u8, i as u8)),
                    6881,
                ),
            )
        })
        .collect();

    group.bench_function("put_512_nodes", |b| {
        b.iter(|| {
            let table = KTable::new(sample_id(1));
            for (id, addr) in &nodes {
                table.put_node(*id, *addr, &[NodeOption::Responded]);
            }
            black_box(table)
        });
    });

    let table = KTable::new(sample_id(1));
    for (id, addr) in &nodes {
        table.put_node(*id, *addr, &[NodeOption::Responded]);
    }
    for i in 0..64u8 {
        table.put_hash(
            sample_id(i),
            &[HashPeer::new(SocketAddr::new(
                IpAddr::V4(Ipv4Addr::new(203, 0, 113, i + 1)),
                6881,
            ))],
        );
    }
    group.bench_function("closest_8", |b| {
        let target = sample_id(200);
        b.iter(|| {
            let out = table.get_closest_nodes(black_box(target));
            black_box(out)
        });
    });
    group.bench_function("filter_known_addrs", |b| {
        let addrs: Vec<IpAddr> = (1..=64u8)
            .map(|i| IpAddr::V4(Ipv4Addr::new(192, 0, 2, i)))
            .collect();
        b.iter(|| {
            let out = table.filter_known_addrs(black_box(&addrs));
            black_box(out)
        });
    });
    group.bench_function("sample_hashes_and_nodes", |b| {
        b.iter(|| {
            let out = table.sample_hashes_and_nodes();
            black_box(out)
        });
    });
    group.finish();
}

fn bench_metainfo(c: &mut Criterion) {
    let info_bytes =
        std::fs::read("internal/protocol/metainfo/examples/ubuntu-23.04-desktop-amd64.iso.torrent")
            .unwrap_or_default();
    if !info_bytes.is_empty() {
        // Torrent file includes top-level dict; use a synthetic multi-file info dict instead if needed.
        if let Ok(torrent) = dhtrawl::protocol::metainfo::parse_info_dict(&info_bytes) {
            debug_assert!(!torrent.name.is_empty());
        }
    }
    let synthetic = b"d5:filesld6:lengthi1048576e4:pathl5:a.mkveed6:lengthi2097152e4:pathl5:b.mkveee4:name4:test12:piece lengthi262144e6:pieces20:01234567890123456789ee";
    let mut group = c.benchmark_group("metainfo");
    group.bench_function("parse_multi_file_info", |b| {
        b.iter(|| {
            let info = parse_info_dict(black_box(synthetic)).unwrap();
            black_box(info)
        });
    });
    group.finish();
}

criterion_group!(benches, bench_codec, bench_ktable, bench_metainfo);
criterion_main!(benches);
