//! Process-local bottom-k sample of dispatched sample_infohashes targets.
use super::{HistogramSnapshot, NodeBucketSnapshot};
use crate::protocol::dht::client::SampleInfoHashesResult;
use crate::protocol::dht::server::{canonical_socket_addr, ClientError};
use crate::protocol::id::Id;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::{hash_map::RandomState, BTreeMap, VecDeque};
use std::hash::BuildHasher;
use std::net::SocketAddr;
use std::sync::Mutex;
use std::time::Duration;

const CAPACITY: usize = 128;
const EVENT_CAPACITY: usize = 4096;
const RETIRED_CAPACITY: usize = 4096;

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
enum AddressFamily {
    Ipv4,
    Ipv6,
    Ipv4Mapped,
    Unknown,
}

impl AddressFamily {
    fn of(addr: Option<SocketAddr>) -> Self {
        match addr {
            Some(SocketAddr::V4(_)) => Self::Ipv4,
            Some(SocketAddr::V6(v6)) if v6.ip().to_ipv4_mapped().is_some() => Self::Ipv4Mapped,
            Some(SocketAddr::V6(_)) => Self::Ipv6,
            None => Self::Unknown,
        }
    }
}

#[derive(Clone, Copy, Default, Serialize)]
struct FamilyCounts {
    ipv4: u64,
    ipv6: u64,
    ipv4_mapped: u64,
    unknown: u64,
}

impl FamilyCounts {
    fn increment(&mut self, family: AddressFamily) {
        match family {
            AddressFamily::Ipv4 => self.ipv4 += 1,
            AddressFamily::Ipv6 => self.ipv6 += 1,
            AddressFamily::Ipv4Mapped => self.ipv4_mapped += 1,
            AddressFamily::Unknown => self.unknown += 1,
        }
    }

    fn reset(self, old: Self) -> bool {
        self.ipv4 < old.ipv4 || self.ipv6 < old.ipv6
            || self.ipv4_mapped < old.ipv4_mapped || self.unknown < old.unknown
    }

    fn delta(self, old: Self) -> Self {
        Self {
            ipv4: self.ipv4.saturating_sub(old.ipv4),
            ipv6: self.ipv6.saturating_sub(old.ipv6),
            ipv4_mapped: self.ipv4_mapped.saturating_sub(old.ipv4_mapped),
            unknown: self.unknown.saturating_sub(old.unknown),
        }
    }
}

#[derive(Clone, Copy, Default, Serialize)]
struct Metrics {
    #[serde(flatten)]
    rpc: NodeBucketSnapshot,
    dispatched_by_family: FamilyCounts,
    cancelled: u64,
    processing_completed: u64,
    processing_cancelled: u64,
    partial_new_hashes: u64,
    cross_window_terminals: u64,
    cross_window_processing: u64,
    response_id_mismatch: u64,
}

impl Metrics {
    fn success_rate(self) -> Option<f64> {
        let completed = self.rpc.success + self.rpc.timeout + self.rpc.other_failure;
        (completed != 0).then(|| self.rpc.success as f64 / completed as f64)
    }

    fn inflight(self) -> u64 {
        self.rpc.dispatched - self.rpc.success - self.rpc.timeout - self.rpc.other_failure - self.cancelled
    }

    fn processing_inflight(self) -> u64 {
        self.rpc.success - self.processing_completed - self.processing_cancelled
    }

    fn reset(self, old: Self) -> bool {
        self.rpc.counter_reset(old.rpc) || self.dispatched_by_family.reset(old.dispatched_by_family)
            || self.cancelled < old.cancelled || self.processing_completed < old.processing_completed
            || self.processing_cancelled < old.processing_cancelled || self.partial_new_hashes < old.partial_new_hashes
            || self.cross_window_terminals < old.cross_window_terminals
            || self.cross_window_processing < old.cross_window_processing
            || self.response_id_mismatch < old.response_id_mismatch
    }

    fn delta(self, old: Self) -> Self {
        Self {
            rpc: self.rpc.delta(old.rpc),
            dispatched_by_family: self.dispatched_by_family.delta(old.dispatched_by_family),
            cancelled: self.cancelled.saturating_sub(old.cancelled),
            processing_completed: self.processing_completed.saturating_sub(old.processing_completed),
            processing_cancelled: self.processing_cancelled.saturating_sub(old.processing_cancelled),
            partial_new_hashes: self.partial_new_hashes.saturating_sub(old.partial_new_hashes),
            cross_window_terminals: self.cross_window_terminals.saturating_sub(old.cross_window_terminals),
            cross_window_processing: self.cross_window_processing.saturating_sub(old.cross_window_processing),
            response_id_mismatch: self.response_id_mismatch.saturating_sub(old.response_id_mismatch),
        }
    }
}

// Only the live table retains the concrete key, for exact collision checking.
type NodeKey = (Id, SocketAddr);

#[derive(Clone)]
struct Record {
    anonymous_id: u64,
    canonical_family: AddressFamily,
    admitted_epoch: u64,
    last_dispatch_epoch: u64,
    metrics: Metrics,
}

struct Entry {
    key: NodeKey,
    record: Record,
}

#[derive(Clone, Copy, Default, Serialize)]
struct SelectionCounts {
    dispatches: u64,
    dispatched_by_family: FamilyCounts,
    selected_dispatches: u64,
    outside_cutoff: u64,
    rank_collisions: u64,
    admissions: u64,
    evictions: u64,
    evicted_rpc_inflight: u64,
    evicted_processing_inflight: u64,
    late_terminals: u64,
    late_processing: u64,
}

impl SelectionCounts {
    fn reset(self, old: Self) -> bool {
        self.dispatched_by_family.reset(old.dispatched_by_family)
            || self.dispatches < old.dispatches
            || self.selected_dispatches < old.selected_dispatches
            || self.outside_cutoff < old.outside_cutoff
            || self.rank_collisions < old.rank_collisions
            || self.admissions < old.admissions
            || self.evictions < old.evictions
            || self.evicted_rpc_inflight < old.evicted_rpc_inflight
            || self.evicted_processing_inflight < old.evicted_processing_inflight
            || self.late_terminals < old.late_terminals
            || self.late_processing < old.late_processing
    }

    fn delta(self, old: Self) -> Self {
        Self {
            dispatched_by_family: self.dispatched_by_family.delta(old.dispatched_by_family),
            dispatches: self.dispatches.saturating_sub(old.dispatches),
            selected_dispatches: self.selected_dispatches.saturating_sub(old.selected_dispatches),
            outside_cutoff: self.outside_cutoff.saturating_sub(old.outside_cutoff),
            rank_collisions: self.rank_collisions.saturating_sub(old.rank_collisions),
            admissions: self.admissions.saturating_sub(old.admissions),
            evictions: self.evictions.saturating_sub(old.evictions),
            evicted_rpc_inflight: self.evicted_rpc_inflight.saturating_sub(old.evicted_rpc_inflight),
            evicted_processing_inflight: self.evicted_processing_inflight.saturating_sub(old.evicted_processing_inflight),
            late_terminals: self.late_terminals.saturating_sub(old.late_terminals),
            late_processing: self.late_processing.saturating_sub(old.late_processing),
        }
    }
}

struct Stratum {
    entries: BTreeMap<u64, Entry>,
    counts: SelectionCounts,
}

impl Default for Stratum {
    fn default() -> Self {
        Self { entries: BTreeMap::new(), counts: SelectionCounts::default() }
    }
}

#[derive(Clone)]
struct Retired {
    sequence: u64,
    epoch: u64,
    record: Record,
}

#[derive(Clone, Copy, Serialize)]
struct Event {
    sequence: u64,
    anonymous_id: u64,
    request_id: u64,
    address_family: AddressFamily,
    dispatch_epoch: u64,
    event_epoch: u64,
    response_epoch: Option<u64>,
    cross_window: bool,
    kind: &'static str,
    retained_at_event: bool,
    interval_secs: Option<i64>,
    elapsed_micros: Option<u64>,
    new_hashes: Option<u64>,
    response_id_matches_target: Option<bool>,
}

struct Table {
    strata: [Stratum; 2],
    epoch: u64,
    has_boundary: bool,
    next_id: u64,
    next_request: u64,
    event_sequence: u64,
    retired_sequence: u64,
    events: VecDeque<Event>,
    retired: VecDeque<Retired>,
    unknown_identity_dispatches: FamilyCounts,
}

impl Default for Table {
    fn default() -> Self {
        Self {
            strata: std::array::from_fn(|_| Stratum::default()),
            epoch: 0, has_boundary: false, next_id: 0, next_request: 0,
            event_sequence: 0, retired_sequence: 0,
            events: VecDeque::new(), retired: VecDeque::new(),
            unknown_identity_dispatches: FamilyCounts::default(),
        }
    }
}

#[derive(Clone, Copy)]
struct Token {
    stratum: usize,
    rank: u64,
    anonymous_id: u64,
    request_id: u64,
    dispatch_epoch: u64,
    family: AddressFamily,
}

impl Table {
    fn admit(&mut self, key: NodeKey, family: AddressFamily, rank: u64, capacity: usize) -> Option<Token> {
        let stratum = usize::from(key.1.is_ipv6());
        let group = &mut self.strata[stratum];
        group.counts.dispatches += 1;
        group.counts.dispatched_by_family.increment(family);

        if let Some(entry) = group.entries.get(&rank) {
            if entry.key != key {
                group.counts.rank_collisions += 1;
                return None;
            }
        } else {
            if group.entries.len() == capacity {
                let cutoff = *group.entries.last_key_value().expect("full sample").0;
                if rank >= cutoff {
                    group.counts.outside_cutoff += 1;
                    return None;
                }
                let (_, evicted) = group.entries.pop_last().expect("full sample");
                group.counts.evictions += 1;
                group.counts.evicted_rpc_inflight += evicted.record.metrics.inflight();
                group.counts.evicted_processing_inflight += evicted.record.metrics.processing_inflight();
                self.retired_sequence += 1;
                if self.retired.len() == RETIRED_CAPACITY {
                    self.retired.pop_front();
                }
                self.retired.push_back(Retired {
                    sequence: self.retired_sequence, epoch: self.epoch, record: evicted.record,
                });
            }
            self.next_id += 1;
            group.counts.admissions += 1;
            group.entries.insert(rank, Entry {
                key,
                record: Record {
                    anonymous_id: self.next_id,
                    canonical_family: if stratum == 0 { AddressFamily::Ipv4 } else { AddressFamily::Ipv6 },
                    admitted_epoch: self.epoch,
                    last_dispatch_epoch: self.epoch,
                    metrics: Metrics::default(),
                },
            });
        }
        let entry = group.entries.get_mut(&rank).expect("selected sample");
        entry.record.last_dispatch_epoch = self.epoch;
        entry.record.metrics.rpc.dispatched += 1;
        entry.record.metrics.dispatched_by_family.increment(family);
        group.counts.selected_dispatches += 1;
        self.next_request += 1;
        Some(Token {
            stratum, rank, anonymous_id: entry.record.anonymous_id,
            request_id: self.next_request, dispatch_epoch: self.epoch, family,
        })
    }

    fn record_event(&mut self, token: Token, kind: &'static str, response_epoch: Option<u64>,
                    interval_secs: Option<i64>, elapsed: Option<Duration>, new_hashes: Option<u64>,
                    id_matches: Option<bool>) {
        let group = &mut self.strata[token.stratum];
        // Generation check also prevents updates to a reused rank.
        let metrics = group.entries.get_mut(&token.rank)
            .filter(|entry| entry.record.anonymous_id == token.anonymous_id)
            .map(|entry| &mut entry.record.metrics);
        let retained = metrics.is_some();
        let processing = new_hashes.is_some();
        if let Some(metrics) = metrics {
            if processing {
                metrics.rpc.new_hashes += new_hashes.unwrap_or(0);
                if kind == "processing_completed" {
                    metrics.processing_completed += 1;
                } else {
                    metrics.processing_cancelled += 1;
                    metrics.partial_new_hashes += new_hashes.unwrap_or(0);
                }
                if response_epoch != Some(self.epoch) {
                    metrics.cross_window_processing += 1;
                }
            } else {
                if token.dispatch_epoch != self.epoch {
                    metrics.cross_window_terminals += 1;
                }
                match kind {
                    "success" => {
                        metrics.rpc.record_success(interval_secs, elapsed.expect("success latency"));
                        if id_matches == Some(false) {
                            metrics.response_id_mismatch += 1;
                        }
                    }
                    "timeout" => metrics.rpc.timeout += 1,
                    "other_failure" => metrics.rpc.other_failure += 1,
                    "cancelled" => metrics.cancelled += 1,
                    _ => unreachable!("unknown sample event"),
                }
            }
        } else if processing {
            group.counts.late_processing += 1;
        } else {
            group.counts.late_terminals += 1;
        }
        self.event_sequence += 1;
        if self.events.len() == EVENT_CAPACITY {
            self.events.pop_front();
        }
        self.events.push_back(Event {
            sequence: self.event_sequence, anonymous_id: token.anonymous_id,
            request_id: token.request_id, address_family: token.family,
            dispatch_epoch: token.dispatch_epoch, event_epoch: self.epoch, response_epoch,
            cross_window: token.dispatch_epoch != self.epoch,
            kind, retained_at_event: retained, interval_secs,
            elapsed_micros: elapsed.map(|d| d.as_micros().min(u64::MAX as u128) as u64),
            new_hashes, response_id_matches_target: id_matches,
        });
    }
}

pub struct NodeSamples {
    hash: RandomState,
    session: Id,
    table: Mutex<Table>,
}

impl Default for NodeSamples {
    fn default() -> Self {
        Self { hash: RandomState::new(), session: Id::random(), table: Mutex::new(Table::default()) }
    }
}

impl NodeSamples {
    pub fn begin(&self, id: Id, addr: Option<SocketAddr>) -> NodeRequest<'_> {
        let family = AddressFamily::of(addr);
        let candidate = addr.filter(|addr| !id.is_zero() && addr.port() != 0).map(|addr| {
            let key = (id, canonical_socket_addr(addr));
            (key, self.hash.hash_one(key))
        });
        let mut table = self.table.lock().unwrap_or_else(|e| e.into_inner());
        let token = match candidate {
            Some((key, rank)) => table.admit(key, family, rank, CAPACITY),
            None => {
                table.unknown_identity_dispatches.increment(family);
                None
            }
        };
        NodeRequest { samples: self, token, target_id: id, response_epoch: None, new_hashes: 0 }
    }

    pub fn snapshot(&self, advance: bool) -> NodeSampleSnapshot {
        let mut table = self.table.lock().unwrap_or_else(|e| e.into_inner());
        let mut records: Vec<_> = table.strata.iter().flat_map(|s| s.entries.values().map(|e| e.record.clone())).collect();
        records.sort_unstable_by_key(|r| r.anonymous_id);
        let snapshot = NodeSampleSnapshot {
            session: self.session,
            epoch: table.epoch,
            has_boundary: table.has_boundary || advance,
            records,
            strata: std::array::from_fn(|i| {
                let group = &table.strata[i];
                StratumSnapshot {
                    counts: group.counts,
                    size: group.entries.len(),
                    cutoff_fraction: if group.entries.len() < CAPACITY { 1.0 } else {
                        // Fraction of the 64-bit rank space strictly below the current cutoff.
                        *group.entries.last_key_value().expect("full sample").0 as f64 / (u64::MAX as f64 + 1.0)
                    },
                }
            }),
            event_sequence: table.event_sequence,
            retired_sequence: table.retired_sequence,
            events: table.events.iter().copied().collect(),
            retired: table.retired.iter().cloned().collect(),
            unknown_identity_dispatches: table.unknown_identity_dispatches,
        };
        if advance {
            table.epoch += 1;
            table.has_boundary = true;
        }
        snapshot
    }
}

// No lock lives across an await. A dropped request records either RPC cancellation
// or partial response processing, depending on which phase was reached.
pub struct NodeRequest<'a> {
    samples: &'a NodeSamples,
    token: Option<Token>,
    target_id: Id,
    response_epoch: Option<u64>,
    new_hashes: u64,
}

impl NodeRequest<'_> {
    pub fn response(&mut self, result: &Result<SampleInfoHashesResult, ClientError>, elapsed: Duration) {
        let Some(token) = self.token else { return; };
        let mut table = self.samples.table.lock().unwrap_or_else(|e| e.into_inner());
        match result {
            Ok(response) => {
                let epoch = table.epoch;
                self.response_epoch = Some(epoch);
                table.record_event(token, "success", Some(epoch), response.interval_raw, Some(elapsed), None,
                                   Some(response.id == self.target_id));
            }
            Err(error) => {
                let kind = if matches!(error, ClientError::Timeout) { "timeout" } else { "other_failure" };
                table.record_event(token, kind, None, None, None, None, None);
                self.token = None;
            }
        }
    }

    pub fn new_hash(&mut self) {
        self.new_hashes += 1;
    }

    pub fn finish_processing(&mut self) {
        if let Some(token) = self.token.take() {
            self.samples.table.lock().unwrap_or_else(|e| e.into_inner()).record_event(
                token, "processing_completed", self.response_epoch, None, None, Some(self.new_hashes), None);
        }
    }
}

impl Drop for NodeRequest<'_> {
    fn drop(&mut self) {
        if let Some(token) = self.token.take() {
            let mut table = self.samples.table.lock().unwrap_or_else(|e| e.into_inner());
            if self.response_epoch.is_some() {
                table.record_event(token, "processing_cancelled", self.response_epoch, None, None, Some(self.new_hashes), None);
            } else {
                table.record_event(token, "cancelled", None, None, None, None, None);
            }
        }
    }
}

#[derive(Clone, Copy, Serialize)]
struct StratumSnapshot {
    counts: SelectionCounts,
    size: usize,
    cutoff_fraction: f64,
}

pub struct NodeSampleSnapshot {
    session: Id,
    epoch: u64,
    has_boundary: bool,
    records: Vec<Record>,
    strata: [StratumSnapshot; 2],
    event_sequence: u64,
    retired_sequence: u64,
    events: Vec<Event>,
    retired: Vec<Retired>,
    unknown_identity_dispatches: FamilyCounts,
}

impl Record {
    fn json(&self, previous: Option<&Record>, window: bool, reset: bool) -> Value {
        let old = previous.map(|r| r.metrics).unwrap_or_default();
        let reset = reset || self.metrics.reset(old);
        let delta = (window && !reset).then(|| self.metrics.delta(old));
        json!({
            "anonymous_id": self.anonymous_id,
            "canonical_family": self.canonical_family,
            "admitted_epoch": self.admitted_epoch,
            "last_dispatch_epoch": self.last_dispatch_epoch,
            "new_in_window": (window && !reset).then_some(previous.is_none()),
            "left_truncated": true,
            "counter_reset": reset,
            "cumulative": self.metrics,
            "delta": delta,
            "rpc_inflight": self.metrics.inflight(),
            "processing_inflight": self.metrics.processing_inflight(),
            "rpc_inflight_at_start": (window && !reset).then(|| old.inflight()),
            "processing_inflight_at_start": (window && !reset).then(|| old.processing_inflight()),
            "success_rate_completed_rpc": self.metrics.success_rate(),
            "success_rate_completed_rpc_delta": delta.and_then(Metrics::success_rate),
            "success_rtt_cumulative": self.metrics.rpc.rtt.summary(&HistogramSnapshot::default()),
            "success_rtt_delta": (window && !reset).then(|| self.metrics.rpc.rtt.summary(&old.rpc.rtt))
        })
    }
}

impl NodeSampleSnapshot {
    pub fn counter_reset(&self, previous: &Self) -> bool {
        self.session != previous.session || self.epoch < previous.epoch
            || self.event_sequence < previous.event_sequence || self.retired_sequence < previous.retired_sequence
            || self.unknown_identity_dispatches.reset(previous.unknown_identity_dispatches)
            || self.strata.iter().zip(previous.strata).any(|(now, old)| now.counts.reset(old.counts))
            || self.records.iter().chain(self.retired.iter().filter(|r| r.sequence > previous.retired_sequence).map(|r| &r.record)).any(|r| previous.records.iter()
                .find(|old| old.anonymous_id == r.anonymous_id).is_some_and(|old| r.metrics.reset(old.metrics)))
    }

    pub fn json(&self, previous: Option<&Self>) -> Value {
        let reset = previous.is_some_and(|old| self.counter_reset(old));
        let valid_previous = previous.filter(|_| !reset);
        let old_event_sequence = valid_previous.map_or(0, |p| p.event_sequence);
        let old_retired_sequence = valid_previous.map_or(0, |p| p.retired_sequence);
        let old_record = |id| valid_previous.and_then(|p| p.records.iter().find(|r| r.anonymous_id == id));
        let records: Vec<_> = self.records.iter().map(|r| r.json(old_record(r.anonymous_id), previous.is_some(), reset)).collect();
        let retired: Vec<_> = self.retired.iter().filter(|r| r.sequence > old_retired_sequence).map(|r| json!({
            "retirement_sequence": r.sequence, "retired_epoch": r.epoch,
            "entry": r.record.json(old_record(r.record.anonymous_id), previous.is_some(), reset)
        })).collect();
        let events: Vec<_> = self.events.iter().filter(|e| e.sequence > old_event_sequence).collect();
        let missing_previous: Vec<_> = valid_previous.into_iter().flat_map(|p| &p.records)
            .filter(|old| !self.records.iter().any(|r| r.anonymous_id == old.anonymous_id)
                && !self.retired.iter().any(|r| r.sequence > old_retired_sequence && r.record.anonymous_id == old.anonymous_id))
            .map(|r| r.anonymous_id).collect();
        let stratum_json = |index: usize| {
            let current = self.strata[index];
            json!({
                "counts": current.counts,
                "delta": valid_previous.map(|p| current.counts.delta(p.strata[index].counts)),
                "size": current.size,
                "empty": current.size == 0,
                "capacity_reached": current.size == CAPACITY,
                "cutoff_fraction": current.cutoff_fraction
            })
        };
        json!({
            "method": "bottom_k_distinct_sample_dispatch_targets",
            "session": self.session,
            "snapshot_epoch": self.epoch,
            "bench_boundary_available": self.has_boundary,
            "previous_snapshot_epoch": previous.map(|p| p.epoch),
            "counter_reset": reset,
            "capacity_per_canonical_family": CAPACITY,
            "strata": {"ipv4_including_mapped": stratum_json(0), "ipv6": stratum_json(1)},
            "unknown_identity_dispatches": self.unknown_identity_dispatches,
            "unknown_identity_dispatches_delta": valid_previous.map(|p| self.unknown_identity_dispatches.delta(p.unknown_identity_dispatches)),
            "entries": records,
            "retired_entries": retired,
            "retired_capacity": RETIRED_CAPACITY,
            "retired_sequence": self.retired_sequence,
            "retired_overwritten_cumulative": self.retired_sequence.saturating_sub(self.retired.len() as u64),
            "retired_missing_in_range": self.retired_sequence.saturating_sub(old_retired_sequence).saturating_sub(retired.len() as u64),
            "previous_entries_missing_retirement": missing_previous,
            "event_capacity": EVENT_CAPACITY,
            "event_sequence": self.event_sequence,
            "events_overwritten_cumulative": self.event_sequence.saturating_sub(self.events.len() as u64),
            "events_missing_in_range": self.event_sequence.saturating_sub(old_event_sequence).saturating_sub(events.len() as u64),
            "events": events,
            "exact_inclusion_probability": null
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(byte: u8) -> NodeKey {
        (Id([byte; 20]), "192.0.2.1:1234".parse().unwrap())
    }

    fn response(id: Id, interval: Option<i64>) -> Result<SampleInfoHashesResult, ClientError> {
        Ok(SampleInfoHashesResult {
            id,
            samples: vec![],
            nodes: vec![],
            num: 0,
            interval: interval.unwrap_or_default(),
            interval_raw: interval,
        })
    }

    #[test]
    fn collision_guard_and_bottom_k_preserve_retained_identity() {
        let mut table = Table::default();
        let first = table.admit(key(1), AddressFamily::Ipv4, 20, 2).unwrap();
        // An equal rank in another canonical family cannot alias this entry.
        let v6_key = (key(1).0, "[2001:db8::1]:1234".parse().unwrap());
        let v6 = table.admit(v6_key, AddressFamily::Ipv6, 20, 2).unwrap();
        assert_ne!(v6.anonymous_id, first.anonymous_id);
        assert!(table.admit(key(2), AddressFamily::Ipv4, 20, 2).is_none());
        let second = table.admit(key(2), AddressFamily::Ipv4, 10, 2).unwrap();
        assert!(table.admit(key(3), AddressFamily::Ipv4, 30, 2).is_none());
        let third = table.admit(key(3), AddressFamily::Ipv4, 5, 2).unwrap();
        assert_ne!(first.anonymous_id, third.anonymous_id);
        for _ in 0..10 {
            assert!(table.admit(key(1), AddressFamily::Ipv4, 20, 2).is_none());
            assert_eq!(table.admit(key(2), AddressFamily::Ipv4, 10, 2).unwrap().anonymous_id,
                       second.anonymous_id);
        }
        assert_eq!(table.strata[0].entries.len(), 2);
        assert_eq!(table.strata[0].counts.rank_collisions, 1);
        assert_eq!(table.strata[0].counts.evictions, 1);
        assert_eq!(table.strata[0].counts.evicted_rpc_inflight, 1);
        assert_eq!(table.strata[0].entries[&10].record.metrics.rpc.dispatched, 11);
        assert_eq!(table.strata[0].entries[&5].record.metrics.rpc.dispatched, 1);
    }

    #[test]
    fn canonical_identity_distinguishes_families_ports_and_unknown() {
        let samples = NodeSamples::default();
        let (id, addr) = key(1);
        let v4 = samples.begin(id, Some(addr));
        let mapped = samples.begin(id, Some("[::ffff:192.0.2.1]:1234".parse().unwrap()));
        let v6 = samples.begin(id, Some("[2001:db8::1]:1234".parse().unwrap()));
        let another_port = samples.begin(id, Some("192.0.2.1:1235".parse().unwrap()));
        let another_id = samples.begin(key(2).0, Some(addr));
        let unknown = samples.begin(id, None);
        let zero = samples.begin(Id::ZERO, Some(addr));
        let original = v4.token.unwrap().anonymous_id;
        assert_eq!(mapped.token.unwrap().anonymous_id, original);
        for other in [v6.token, another_port.token, another_id.token] {
            assert_ne!(other.unwrap().anonymous_id, original);
        }
        assert!(unknown.token.is_none());
        assert!(zero.token.is_none());
        let snapshot = samples.snapshot(false);
        assert_eq!(snapshot.strata[0].size, 3);
        assert_eq!(snapshot.strata[1].size, 1);
        let metrics = snapshot.records.iter().find(|r| r.anonymous_id == original).unwrap().metrics;
        assert_eq!(metrics.dispatched_by_family.ipv4, 1);
        assert_eq!(metrics.dispatched_by_family.ipv4_mapped, 1);
        assert_eq!(snapshot.unknown_identity_dispatches.unknown, 1);
        assert_eq!(snapshot.unknown_identity_dispatches.ipv4, 1);
        let json = snapshot.json(None).to_string();
        assert!(!json.contains("192.0.2.1"));
        assert!(!json.contains("2001:db8"));
        assert!(!json.contains(&id.to_string()));
    }

    #[test]
    fn raw_intervals_and_response_yield_follow_identity_across_windows() {
        let samples = NodeSamples::default();
        let (id, addr) = key(1);
        let initial = samples.snapshot(true);
        let mut request = samples.begin(id, Some(addr));
        let before = samples.snapshot(true);
        assert_eq!(before.records[0].metrics.inflight(), 1);
        assert_eq!(before.json(Some(&initial))["entries"][0]["delta"]["dispatched"], 1);
        // HTTP snapshot leaves the epoch alone.
        assert_eq!(samples.snapshot(false).epoch, before.epoch + 1);
        request.response(&response(id, Some(-7)), Duration::from_millis(13));
        request.new_hash();
        request.new_hash();
        let middle = samples.snapshot(true);
        let middle_json = middle.json(Some(&before));
        let entry = &middle_json["entries"][0];
        assert_eq!(entry["delta"]["success"], 1);
        assert_eq!(entry["delta"]["dispatched"], 0);
        assert_eq!(entry["delta"]["cross_window_terminals"], 1);
        assert_eq!(entry["rpc_inflight_at_start"], 1);
        assert_eq!(entry["processing_inflight"], 1);
        assert_eq!(entry["success_rtt_delta"]["samples"], 1);
        assert_eq!(entry["success_rtt_delta"]["sum_micros"], 13000);
        assert_eq!(middle_json["events"][0]["interval_secs"], -7);
        request.finish_processing();

        for interval in [Some(0), None, Some(47)] {
            let mut request = samples.begin(id, Some(addr));
            request.response(&response(id, interval), Duration::from_millis(2));
            request.finish_processing();
        }
        let after = samples.snapshot(true);
        let json = after.json(Some(&middle));
        let entry = &json["entries"][0];
        assert_eq!(entry["anonymous_id"], middle_json["entries"][0]["anonymous_id"]);
        assert_eq!(entry["delta"]["success"], 3);
        assert_eq!(entry["delta"]["new_hashes"], 2);
        assert_eq!(entry["delta"]["processing_completed"], 4);
        assert_eq!(entry["delta"]["cross_window_processing"], 1);
        assert_eq!(entry["cumulative"]["interval_present"], 3);
        assert_eq!(entry["cumulative"]["interval_missing"], 1);
        assert_eq!(entry["cumulative"]["interval_nonpositive"], 2);
        assert_eq!(entry["success_rtt_cumulative"]["samples"], 4);
        let events = json["events"].as_array().unwrap();
        assert_eq!(events[0]["request_id"], middle_json["events"][0]["request_id"]);
        assert_eq!(events[0]["new_hashes"], 2);
        assert_eq!(events[1]["interval_secs"], 0);
        assert!(events[3]["interval_secs"].is_null());
        assert_eq!(events[5]["interval_secs"], 47);
    }

    #[test]
    fn rpc_cancel_timeout_and_partial_processing_conserve_counts() {
        let samples = NodeSamples::default();
        let (id, addr) = key(1);
        let pending = samples.begin(id, Some(addr));
        let before = samples.snapshot(true);
        drop(pending);
        let mut timed_out = samples.begin(id, Some(addr));
        timed_out.response(&Err(ClientError::Timeout), Duration::from_secs(1));
        drop(timed_out);
        let mut failed = samples.begin(id, Some(addr));
        failed.response(&Err(ClientError::MissingReturn), Duration::from_millis(10));
        drop(failed);
        let mut partial = samples.begin(id, Some(addr));
        partial.response(&response(key(2).0, None), Duration::from_millis(8));
        partial.new_hash();
        drop(partial);
        let after = samples.snapshot(true);
        let m = after.records[0].metrics;
        assert_eq!(m.rpc.dispatched, 4);
        assert_eq!(m.rpc.timeout, 1);
        assert_eq!(m.rpc.other_failure, 1);
        assert_eq!(m.rpc.success, 1);
        assert_eq!(m.cancelled, 1);
        assert_eq!(m.processing_cancelled, 1);
        assert_eq!(m.partial_new_hashes, 1);
        assert_eq!(m.response_id_mismatch, 1);
        assert_eq!(m.inflight(), 0);
        assert_eq!(m.processing_inflight(), 0);
        assert_eq!(m.success_rate(), Some(1.0 / 3.0));
        let json = after.json(Some(&before));
        assert_eq!(json["entries"][0]["delta"]["cancelled"], 1);
        assert_eq!(json["entries"][0]["delta"]["cross_window_terminals"], 1);
        assert_eq!(json["events"][4]["kind"], "processing_cancelled");
    }

    #[test]
    fn within_window_replacement_and_late_terminal_keep_separate_identities() {
        let samples = NodeSamples::default();
        let first = samples.table.lock().unwrap().admit(key(1), AddressFamily::Ipv4, 20, 1).unwrap();
        let before = samples.snapshot(true);
        let second = {
            let mut table = samples.table.lock().unwrap();
            let second = table.admit(key(2), AddressFamily::Ipv4, 10, 1).unwrap();
            table.record_event(first, "success", Some(1), Some(15), Some(Duration::from_millis(2)), None, Some(true));
            table.record_event(first, "processing_completed", Some(1), None, None, Some(4), None);
            table.record_event(second, "timeout", None, None, None, None, None);
            second
        };
        let after = samples.snapshot(true);
        let json = after.json(Some(&before));
        assert_eq!(json["entries"][0]["anonymous_id"], second.anonymous_id);
        assert_eq!(json["entries"][0]["delta"]["dispatched"], 1);
        assert_eq!(json["entries"][0]["delta"]["timeout"], 1);
        assert_eq!(json["entries"][0]["delta"]["success"], 0);
        assert_eq!(json["retired_entries"][0]["entry"]["anonymous_id"], first.anonymous_id);
        assert_eq!(json["retired_entries"][0]["entry"]["delta"]["dispatched"], 0);
        assert_eq!(json["retired_entries"][0]["entry"]["rpc_inflight"], 1);
        assert_eq!(json["strata"]["ipv4_including_mapped"]["delta"]["late_terminals"], 1);
        assert_eq!(json["strata"]["ipv4_including_mapped"]["delta"]["late_processing"], 1);
        assert_eq!(json["events"][0]["retained_at_event"], false);
        assert_eq!(json["events"][1]["new_hashes"], 4);
        assert_eq!(json["events"][1]["anonymous_id"], first.anonymous_id);
        assert_eq!(samples.snapshot(true).json(Some(&after))["retired_entries"], json!([]));
    }

    #[test]
    fn admission_and_retirement_in_one_window_still_has_its_own_delta() {
        let samples = NodeSamples::default();
        let before = samples.snapshot(true);
        let first = {
            let mut table = samples.table.lock().unwrap();
            let first = table.admit(key(1), AddressFamily::Ipv4, 5, 1).unwrap();
            table.record_event(first, "cancelled", None, None, None, None, None);
            table.admit(key(2), AddressFamily::Ipv4, 1, 1).unwrap();
            first
        };
        let after = samples.snapshot(true);
        let json = after.json(Some(&before));
        let retired = &json["retired_entries"][0]["entry"];
        assert_eq!(retired["anonymous_id"], first.anonymous_id);
        assert_eq!(retired["new_in_window"], true);
        assert_eq!(retired["delta"]["dispatched"], 1);
        assert_eq!(retired["delta"]["cancelled"], 1);
        assert_eq!(json["entries"][0]["delta"]["cancelled"], 0);
    }

    #[test]
    fn bounded_rings_expose_missing_events_and_retirement_records() {
        let samples = NodeSamples::default();
        let initial_token = samples.table.lock().unwrap()
            .admit(key(2), AddressFamily::Ipv4, u64::MAX, 1).unwrap();
        let before = samples.snapshot(true);
        let replacement_count = EVENT_CAPACITY.max(RETIRED_CAPACITY) + 1;
        {
            let mut table = samples.table.lock().unwrap();
            for rank in (0..replacement_count as u64).rev() {
                let distinct_key = (key(1).0, SocketAddr::new(key(1).1.ip(), (rank + 1) as u16));
                let token = table.admit(distinct_key, AddressFamily::Ipv4, rank, 1).unwrap();
                table.record_event(token, "cancelled", None, None, None, None, None);
            }
        }
        let after = samples.snapshot(true);
        let json = after.json(Some(&before));
        assert_eq!(json["event_capacity"], EVENT_CAPACITY);
        assert_eq!(json["events"].as_array().unwrap().len(), EVENT_CAPACITY);
        assert_eq!(json["events_missing_in_range"], replacement_count - EVENT_CAPACITY);
        assert_eq!(json["retired_capacity"], RETIRED_CAPACITY);
        assert_eq!(json["retired_entries"].as_array().unwrap().len(), RETIRED_CAPACITY);
        assert_eq!(json["retired_missing_in_range"], replacement_count - RETIRED_CAPACITY);
        assert_eq!(json["retired_overwritten_cumulative"], replacement_count - RETIRED_CAPACITY);
        assert_eq!(json["previous_entries_missing_retirement"], json!([initial_token.anonymous_id]));
        let next = samples.snapshot(true).json(Some(&after));
        assert_eq!(next["retired_missing_in_range"], 0);
        assert_eq!(next["retired_overwritten_cumulative"], replacement_count - RETIRED_CAPACITY);
        assert_eq!(next["previous_entries_missing_retirement"], json!([]));
    }

    #[test]
    fn session_or_counter_reset_invalidates_deltas() {
        let samples = NodeSamples::default();
        let request = samples.begin(key(1).0, Some(key(1).1));
        let before = samples.snapshot(true);
        let mut after = samples.snapshot(true);
        after.records[0].metrics = Metrics::default();
        let json = after.json(Some(&before));
        assert_eq!(json["counter_reset"], true);
        assert!(json["entries"][0]["delta"].is_null());
        drop(request);
        let other = NodeSamples::default().snapshot(true);
        assert!(other.counter_reset(&before));
    }
}
