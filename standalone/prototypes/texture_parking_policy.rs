//! Experimental, runtime-independent policy core for full-resolution texture parking.
//!
//! This file is deliberately NOT wired into SandBar's renderer. It contains only
//! deterministic planning and candidate selection. D3D12 resource eligibility,
//! descriptor ownership, uploads, fences, and retirement must be implemented by
//! the renderer integration before this policy can move a real texture.
//!
//! The policy preserves complete textures: it never changes mip levels or quality.

use std::cmp::Reverse;
use std::collections::VecDeque;

pub const DEFAULT_BAND_BYTES: u64 = 384 << 20;
pub const DEFAULT_MOVE_LIMIT_BYTES: u64 = 256 << 20;
pub const DEFAULT_MIN_TEXTURE_BYTES: u64 = 64 << 10;
pub const DEFAULT_PENDING_TTL_MS: u64 = 15_000;
pub const DEFAULT_MOVE_PROTECTION_MS: u64 = 30_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Usage {
    NoVisibleSlot,
    Idle,
    Unknown,
    RecentlyUsed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub id: u64,
    pub bytes: u64,
    /// Lower values mean a less-full pool block.
    pub block_fullness_per_mille: u16,
    /// Monotonic timestamp in milliseconds.
    pub last_used_ms: u64,
    pub usage: Usage,
    pub parked: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Budget {
    pub card_used_bytes: u64,
    pub card_target_bytes: u64,
    pub pending_park_bytes: u64,
    pub band_bytes: u64,
    pub move_limit_bytes: u64,
}

impl Budget {
    /// Returns (bytes_to_park, bytes_allowed_to_promote).
    /// Pending moves suppress promotion and are subtracted from parking demand.
    pub fn plan(self) -> (u64, u64) {
        let park = self.card_used_bytes
            .saturating_sub(self.card_target_bytes)
            .saturating_sub(self.pending_park_bytes)
            .min(self.move_limit_bytes);
        let promote = if self.pending_park_bytes != 0 {
            0
        } else {
            self.card_target_bytes
                .saturating_sub(self.band_bytes)
                .saturating_sub(self.card_used_bytes)
                .min(self.move_limit_bytes)
        };
        (park, promote)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Policy {
    pub band_bytes: u64,
    pub move_limit_bytes: u64,
    pub min_texture_bytes: u64,
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            band_bytes: DEFAULT_BAND_BYTES,
            move_limit_bytes: DEFAULT_MOVE_LIMIT_BYTES,
            min_texture_bytes: DEFAULT_MIN_TEXTURE_BYTES,
        }
    }
}

impl Policy {
    pub fn budget(self, card_used_bytes: u64, card_target_bytes: u64, pending_park_bytes: u64) -> Budget {
        Budget {
            card_used_bytes,
            card_target_bytes,
            pending_park_bytes,
            band_bytes: self.band_bytes,
            move_limit_bytes: self.move_limit_bytes,
        }
    }

    /// Deterministic parking order: no visible slot, idle, unknown; then
    /// emptiest block and oldest use. Recently-used and undersized textures
    /// are never selected. Selection is bounded by the byte budget.
    pub fn choose_to_park(self, candidates: &[Candidate], need_bytes: u64) -> Vec<Candidate> {
        let mut eligible: Vec<_> = candidates.iter().copied()
            .filter(|c| !c.parked && c.bytes >= self.min_texture_bytes && c.usage != Usage::RecentlyUsed)
            .collect();
        eligible.sort_by_key(|c| (c.usage, c.block_fullness_per_mille, c.last_used_ms, c.id));
        take_covering(eligible, need_bytes)
    }

    /// Restore only recently-used parked textures. Most recently used first;
    /// skip an item that does not fit and continue looking for smaller ones.
    pub fn choose_to_promote(self, candidates: &[Candidate], room_bytes: u64) -> Vec<Candidate> {
        let mut eligible: Vec<_> = candidates.iter().copied()
            .filter(|c| c.parked && c.usage == Usage::RecentlyUsed && c.bytes >= self.min_texture_bytes)
            .collect();
        eligible.sort_by_key(|c| (Reverse(c.last_used_ms), c.id));
        let mut used = 0u64;
        eligible.into_iter().filter(|c| {
            if let Some(next) = used.checked_add(c.bytes).filter(|n| *n <= room_bytes) {
                used = next;
                true
            } else {
                false
            }
        }).collect()
    }
}

fn take_covering(candidates: Vec<Candidate>, need: u64) -> Vec<Candidate> {
    let mut total = 0u64;
    let mut selected = Vec::new();
    for candidate in candidates {
        if total >= need { break; }
        total = total.saturating_add(candidate.bytes);
        selected.push(candidate);
    }
    selected
}

/// Tracks recently parked bytes until DXGI's reported local-memory use catches up.
#[derive(Default, Debug)]
pub struct PendingParks {
    entries: VecDeque<(u64, u64)>,
}

impl PendingParks {
    pub fn record(&mut self, now_ms: u64, bytes: u64) {
        if bytes != 0 { self.entries.push_back((now_ms, bytes)); }
    }

    pub fn expire(&mut self, now_ms: u64, ttl_ms: u64) {
        while self.entries.front().is_some_and(|(at, _)| now_ms.saturating_sub(*at) >= ttl_ms) {
            self.entries.pop_front();
        }
    }

    pub fn bytes(&self) -> u64 {
        self.entries.iter().fold(0u64, |sum, (_, bytes)| sum.saturating_add(*bytes))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIB: u64 = 1 << 20;

    fn candidate(id: u64, mib: u64, fullness: u16, last: u64, usage: Usage, parked: bool) -> Candidate {
        Candidate { id, bytes: mib * MIB, block_fullness_per_mille: fullness, last_used_ms: last, usage, parked }
    }

    #[test]
    fn hysteresis_and_pending_bytes_prevent_ping_pong() {
        let p = Policy::default();
        assert_eq!(p.budget(9_700*MIB, 9_600*MIB, 0).plan(), (100*MIB, 0));
        assert_eq!(p.budget(9_600*MIB, 9_600*MIB, 0).plan(), (0, 0));
        assert_eq!(p.budget(9_000*MIB, 9_600*MIB, 0).plan(), (0, 216*MIB));
        assert_eq!(p.budget(9_000*MIB, 9_600*MIB, MIB).plan(), (0, 0));
    }

    #[test]
    fn parking_prefers_unseen_then_idle_then_unknown_and_never_recent() {
        let p = Policy::default();
        let items = [
            candidate(1, 4, 100, 1, Usage::Unknown, false),
            candidate(2, 4, 900, 2, Usage::Idle, false),
            candidate(3, 4, 1, 3, Usage::RecentlyUsed, false),
            candidate(4, 4, 800, 4, Usage::NoVisibleSlot, false),
            candidate(5, 4, 200, 5, Usage::Idle, false),
        ];
        let chosen = p.choose_to_park(&items, 8*MIB);
        assert_eq!(chosen.iter().map(|c| c.id).collect::<Vec<_>>(), [4, 5]);
    }

    #[test]
    fn promotion_is_recent_first_but_fits_smaller_textures() {
        let p = Policy::default();
        let items = [
            candidate(1, 8, 0, 10, Usage::RecentlyUsed, true),
            candidate(2, 8, 0, 90, Usage::RecentlyUsed, true),
            candidate(3, 2, 0, 50, Usage::RecentlyUsed, true),
            candidate(4, 8, 0, 70, Usage::Idle, true),
        ];
        let chosen = p.choose_to_promote(&items, 10*MIB);
        assert_eq!(chosen.iter().map(|c| c.id).collect::<Vec<_>>(), [2, 3]);
    }

    #[test]
    fn pending_bytes_expire_safely() {
        let mut pending = PendingParks::default();
        pending.record(100, 20*MIB);
        pending.record(200, 30*MIB);
        pending.expire(15_099, DEFAULT_PENDING_TTL_MS);
        assert_eq!(pending.bytes(), 50*MIB);
        pending.expire(15_100, DEFAULT_PENDING_TTL_MS);
        assert_eq!(pending.bytes(), 30*MIB);
        pending.expire(15_200, DEFAULT_PENDING_TTL_MS);
        assert_eq!(pending.bytes(), 0);
    }

    #[test]
    fn zero_need_and_undersized_candidates_move_nothing() {
        let p = Policy::default();
        let small = [candidate(1, 0, 0, 0, Usage::Idle, false)];
        assert!(p.choose_to_park(&small, 0).is_empty());
        assert!(p.choose_to_park(&small, MIB).is_empty());
    }
}
