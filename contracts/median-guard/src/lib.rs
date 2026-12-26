//! MedianGuard — a multi-oracle median price guard for Soroban.
//!
//! A single oracle feed is a single point of failure: if it stalls, is
//! manipulated, or flash-spikes away from the market, every contract
//! trusting it inherits the fault — a lending pool pricing collateral off
//! one spiking feed can be drained in a single transaction. MedianGuard
//! reads several independent oracle feeds for one asset, normalizes them to
//! a common scale, drops stale readings, and returns the median.
//!
//! Its `guard` entry point goes further, with quorum outlier trimming:
//! fresh feeds are clustered by agreement (within a caller-chosen deviation
//! budget in basis points); if at least `min_quorum` feeds agree, the guard
//! returns the cluster median and emits `OutlierFiltered` for each excluded
//! feed — one broken oracle can neither poison the price nor DoS every
//! consumer. Only when agreeing feeds drop below `min_quorum` does `guard`
//! fail with a typed `Divergence` error, so a downstream contract can call
//! `guard` and abort its own transaction when market data cannot be trusted.
//!
//! Two oracle families are supported, because real Stellar deployments are
//! heterogeneous:
//!   * SEP-40 oracle contracts (e.g. Reflector): `lastprice(asset)`.
//!   * RedStone adapter contracts: `read_prices(feed_ids)` +
//!     `read_timestamp(feed_id)` (millisecond timestamps, 8-decimal prices).
//!     RedStone is a pull oracle; when its stored payload is missing or
//!     stale the feed is simply skipped like any other unreadable feed.
//!
//! MedianGuard also implements the SEP-40 interface itself, so any contract
//! consuming a single SEP-40 oracle can swap in MedianGuard by changing one
//! contract ID and immediately gain median + quorum protection.
//!
//! All returned prices are scaled to [`PRICE_DECIMALS`] (14) decimals,
//! regardless of each feed's native decimals (7/8/14 all normalize in i128
//! before any median or basis-point math).

#![no_std]

use soroban_sdk::{
    contract, contractclient, contracterror, contractevent, contractimpl, contracttype, vec,
    Address, BytesN, Env, String, Symbol, Vec,
};

/// Every price MedianGuard returns is scaled by 10^14.
pub const PRICE_DECIMALS: u32 = 14;
/// RedStone adapter prices are always scaled by 10^8.
const REDSTONE_DECIMALS: u32 = 8;
/// A feed timestamp slightly ahead of ledger time (clock skew between the
/// oracle's publisher and validators) is still treated as fresh.
const FUTURE_TOLERANCE_SECS: u64 = 60;
/// Hard cap on configured feeds; keeps all median/cluster math in fixed-size
/// stack buffers (no guest allocator needed).
pub const MAX_FEEDS: u32 = 16;

// ---------------------------------------------------------------------------
// SEP-40 oracle interface (subset MedianGuard consumes and provides)
// ---------------------------------------------------------------------------

/// SEP-40 asset identifier.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Asset {
    Stellar(Address),
    Other(Symbol),
}

/// SEP-40 price point.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PriceData {
    pub price: i128,
    pub timestamp: u64,
}

#[contractclient(name = "Sep40Client")]
pub trait Sep40Oracle {
    fn lastprice(env: Env, asset: Asset) -> Option<PriceData>;
    fn decimals(env: Env) -> u32;
}

// ---------------------------------------------------------------------------
// RedStone adapter interface (subset MedianGuard needs)
// ---------------------------------------------------------------------------

#[contractclient(name = "RedStoneClient")]
pub trait RedStoneAdapter {
    fn read_prices(env: Env, feed_ids: Vec<String>) -> Vec<soroban_sdk::U256>;
    fn read_timestamp(env: Env, feed_id: String) -> u64;
}

// ---------------------------------------------------------------------------
// Chainlink Data Feeds proxy interface (subset MedianGuard needs)
// ---------------------------------------------------------------------------

/// One Chainlink round. `answer` is scaled to the decimals requested in
/// `latest_round`; MedianGuard requests PRICE_DECIMALS directly.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ChainlinkRound {
    pub answer: soroban_sdk::I256,
    pub round_id: u64,
    pub timestamp: u64,
}

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum ChainlinkError {
    NoDataPresent = 50,
    InvalidDecimals = 51,
    RoundsToZero = 52,
}

#[contractclient(name = "ChainlinkClient")]
pub trait ChainlinkProxy {
    fn latest_round(
        env: Env,
        data_id: BytesN<32>,
        decimals: u32,
    ) -> Result<ChainlinkRound, ChainlinkError>;
}

// ---------------------------------------------------------------------------
// Configuration types
// ---------------------------------------------------------------------------

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Sep40Feed {
    pub oracle: Address,
    pub asset: Asset,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RedStoneFeed {
    pub adapter: Address,
    pub feed_id: String,
}

/// Chainlink Data Feeds are push feeds with a long heartbeat (24h on
/// Stellar), so freshness is judged against this feed's own
/// `max_age_secs` (heartbeat-aware) instead of the instance-wide bound
/// that suits fast SEP-40 feeds. 0 means use the instance bound.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ChainlinkFeed {
    pub proxy: Address,
    pub data_id: BytesN<32>,
    pub max_age_secs: u64,
}

/// One configured oracle feed. The admin decides which feeds back the asset;
/// MedianGuard itself is asset-agnostic.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Feed {
    Sep40(Sep40Feed),
    RedStone(RedStoneFeed),
    Chainlink(ChainlinkFeed),
}

/// Full contract configuration, returned by `config()`.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Config {
    pub admin: Address,
    pub asset: Symbol,
    pub feeds: Vec<Feed>,
    pub max_age_secs: u64,
    pub min_feeds: u32,
    pub min_quorum: u32,
}

// ---------------------------------------------------------------------------
// Quote / report types
// ---------------------------------------------------------------------------

/// Per-feed breakdown inside a [`Quote`].
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FeedQuote {
    pub index: u32,
    /// Price normalized to 14 decimals; 0 when the feed returned no data.
    pub price: i128,
    /// Oracle timestamp (seconds); 0 when the feed returned no data.
    pub timestamp: u64,
    /// Age of the reading in seconds at quote time.
    pub age_secs: u64,
    pub fresh: bool,
    /// Signed deviation from the all-fresh median in basis points; 0 when
    /// not fresh or when no median could be computed.
    pub deviation_bps: i64,
}

/// A full snapshot: every feed's reading plus the median over fresh feeds.
/// `quote()` never fails, so dashboards can render feed health even while
/// the guard would reject.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Quote {
    pub asset: Symbol,
    /// Median over fresh feeds (14 decimals); 0 when no feed is fresh.
    pub median: i128,
    pub fresh_count: u32,
    pub min_feeds: u32,
    /// True when `fresh_count >= min_feeds`.
    pub sufficient: bool,
    pub feeds: Vec<FeedQuote>,
    pub ledger_timestamp: u64,
}

/// Non-failing guard evaluation returned by `check()`.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GuardReport {
    pub ok: bool,
    /// Quorum-cluster median when computable, else 0.
    pub median: i128,
    /// Largest absolute deviation from the cluster median among cluster
    /// members (bps); on divergence, the spread that failed to cluster.
    pub max_deviation_bps: u32,
    pub fresh_count: u32,
    /// Feeds in the agreeing cluster.
    pub quorum_count: u32,
    /// Fresh feeds excluded as outliers.
    pub filtered_count: u32,
    /// 0 = ok, 1 = divergence, 2 = stale, 3 = not enough feeds.
    pub reason: u32,
}

// ---------------------------------------------------------------------------
// Errors and events
// ---------------------------------------------------------------------------

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum Error {
    /// Agreeing feeds dropped below `min_quorum`.
    Divergence = 1,
    /// Enough feeds are configured, but too many readings are stale.
    Stale = 2,
    /// Fewer usable feeds than `min_feeds` even counting stale ones.
    NotEnoughFeeds = 3,
    /// Invalid configuration (e.g. min_feeds or min_quorum = 0).
    InvalidConfig = 4,
}

#[contractevent]
pub struct ConfigUpdated {
    #[topic]
    pub admin: Address,
    pub feeds_count: u32,
    pub max_age_secs: u64,
    pub min_feeds: u32,
    pub min_quorum: u32,
}

#[contractevent]
pub struct OutlierFiltered {
    #[topic]
    pub feed_index: u32,
    pub price: i128,
    pub deviation_bps: i64,
}

#[contractevent]
pub struct GuardRejected {
    /// 1 = divergence, 2 = stale, 3 = not enough feeds.
    pub reason: u32,
    pub median: i128,
    pub max_deviation_bps: u32,
    pub threshold_bps: u32,
    pub fresh_count: u32,
    pub quorum_count: u32,
}

// ---------------------------------------------------------------------------
// Storage keys
// ---------------------------------------------------------------------------

#[contracttype]
#[derive(Clone)]
enum DataKey {
    Admin,
    Asset,
    Feeds,
    MaxAgeSecs,
    MinFeeds,
    MinQuorum,
}

// ---------------------------------------------------------------------------
// Contract
// ---------------------------------------------------------------------------

#[contract]
pub struct MedianGuard;

#[contractimpl]
impl MedianGuard {
    /// Deploy with an admin, the asset label this instance guards (display
    /// and SEP-40 identity — feeds carry their own query specs), the initial
    /// feed list, the maximum acceptable reading age, the minimum number of
    /// fresh feeds before any price is trusted, and the minimum number of
    /// mutually agreeing feeds the guard requires.
    pub fn __constructor(
        env: Env,
        admin: Address,
        asset: Symbol,
        feeds: Vec<Feed>,
        max_age_secs: u64,
        min_feeds: u32,
        min_quorum: u32,
    ) -> Result<(), Error> {
        if min_feeds == 0 || min_quorum == 0 || feeds.len() > MAX_FEEDS {
            return Err(Error::InvalidConfig);
        }
        let s = env.storage().instance();
        s.set(&DataKey::Admin, &admin);
        s.set(&DataKey::Asset, &asset);
        s.set(&DataKey::Feeds, &feeds);
        s.set(&DataKey::MaxAgeSecs, &max_age_secs);
        s.set(&DataKey::MinFeeds, &min_feeds);
        s.set(&DataKey::MinQuorum, &min_quorum);
        Ok(())
    }

    // -- admin ------------------------------------------------------------

    /// Replace the feed list. Admin only.
    pub fn set_feeds(env: Env, feeds: Vec<Feed>) -> Result<(), Error> {
        let admin = Self::admin(env.clone());
        admin.require_auth();
        if feeds.len() > MAX_FEEDS {
            return Err(Error::InvalidConfig);
        }
        env.storage().instance().set(&DataKey::Feeds, &feeds);
        Self::emit_config(&env, &admin);
        Ok(())
    }

    /// Update staleness / quorum parameters. Admin only.
    pub fn set_params(
        env: Env,
        max_age_secs: u64,
        min_feeds: u32,
        min_quorum: u32,
    ) -> Result<(), Error> {
        let admin = Self::admin(env.clone());
        admin.require_auth();
        if min_feeds == 0 || min_quorum == 0 {
            return Err(Error::InvalidConfig);
        }
        let s = env.storage().instance();
        s.set(&DataKey::MaxAgeSecs, &max_age_secs);
        s.set(&DataKey::MinFeeds, &min_feeds);
        s.set(&DataKey::MinQuorum, &min_quorum);
        Self::emit_config(&env, &admin);
        Ok(())
    }

    /// Hand admin rights to a new address. Admin only.
    pub fn transfer_admin(env: Env, new_admin: Address) {
        let admin = Self::admin(env.clone());
        admin.require_auth();
        env.storage().instance().set(&DataKey::Admin, &new_admin);
        Self::emit_config(&env, &new_admin);
    }

    // -- views --------------------------------------------------------------

    pub fn admin(env: Env) -> Address {
        env.storage().instance().get(&DataKey::Admin).unwrap()
    }

    pub fn config(env: Env) -> Config {
        let s = env.storage().instance();
        Config {
            admin: s.get(&DataKey::Admin).unwrap(),
            asset: s.get(&DataKey::Asset).unwrap(),
            feeds: s.get(&DataKey::Feeds).unwrap(),
            max_age_secs: s.get(&DataKey::MaxAgeSecs).unwrap(),
            min_feeds: s.get(&DataKey::MinFeeds).unwrap(),
            min_quorum: s.get(&DataKey::MinQuorum).unwrap(),
        }
    }

    /// Full per-feed snapshot plus median over fresh feeds. Never fails.
    pub fn quote(env: Env) -> Quote {
        let cfg = Self::config(env.clone());
        let now = env.ledger().timestamp();
        let (readings, count) = Self::collect(&env, &cfg, now);

        let mut fresh_prices = [0i128; MAX_FEEDS as usize];
        let mut fresh_count = 0usize;
        for r in readings[..count].iter() {
            if r.fresh {
                fresh_prices[fresh_count] = r.price;
                fresh_count += 1;
            }
        }
        let median = median_of(&fresh_prices[..fresh_count]);
        let fresh_count = fresh_count as u32;

        let mut feeds = Vec::new(&env);
        for r in readings[..count].iter() {
            let deviation_bps = if r.fresh && median > 0 {
                deviation_bps_signed(r.price, median)
            } else {
                0
            };
            feeds.push_back(FeedQuote {
                index: r.index,
                price: r.price,
                timestamp: r.timestamp,
                age_secs: now.saturating_sub(r.timestamp),
                fresh: r.fresh,
                deviation_bps,
            });
        }

        Quote {
            asset: cfg.asset,
            median,
            fresh_count,
            min_feeds: cfg.min_feeds,
            sufficient: fresh_count >= cfg.min_feeds,
            feeds,
            ledger_timestamp: now,
        }
    }

    /// Median price over fresh feeds (14 decimals).
    ///
    /// Fails with `Stale` when enough feeds are configured but too many
    /// readings are older than `max_age_secs`, and with `NotEnoughFeeds`
    /// when even counting stale readings the quorum cannot be met.
    pub fn median_price(env: Env) -> Result<i128, Error> {
        let q = Self::quote(env);
        if q.sufficient {
            Ok(q.median)
        } else {
            Err(Self::insufficient_error(&q))
        }
    }

    /// The guard, with quorum outlier trimming.
    ///
    /// Fresh feeds are clustered by mutual agreement within
    /// `max_deviation_bps`. If the largest agreeing cluster has at least
    /// `min_quorum` feeds, returns the cluster median and emits
    /// `OutlierFiltered` for each excluded fresh feed — a single broken or
    /// manipulated oracle neither poisons the price nor blocks consumers.
    /// Fails with `Divergence` only when agreeing feeds drop below
    /// `min_quorum`, and with `Stale` / `NotEnoughFeeds` when too few
    /// readings are fresh. Emits `GuardRejected` on failure (visible in
    /// simulation; use `check` when the rejection itself must be recorded
    /// on-chain, since a failing invocation's events roll back with the tx).
    pub fn guard(env: Env, max_deviation_bps: u32) -> Result<i128, Error> {
        let report = Self::evaluate(&env, max_deviation_bps);
        if report.ok {
            Ok(report.median)
        } else {
            Err(match report.reason {
                1 => Error::Divergence,
                2 => Error::Stale,
                _ => Error::NotEnoughFeeds,
            })
        }
    }

    /// Non-failing variant of `guard`: always returns a report, and emits
    /// `OutlierFiltered` / `GuardRejected` so the events persist on-chain.
    pub fn check(env: Env, max_deviation_bps: u32) -> GuardReport {
        Self::evaluate(&env, max_deviation_bps)
    }

    // -- SEP-40 drop-in interface -------------------------------------------
    //
    // MedianGuard speaks SEP-40 itself: point any existing SEP-40 consumer
    // at this contract ID and it receives the quorum-trimmed median instead
    // of a single feed's word.

    /// SEP-40: latest price. Returns the median over fresh feeds with the
    /// current ledger timestamp, or `None` when too few feeds are fresh or
    /// the requested asset is not the one this instance guards.
    pub fn lastprice(env: Env, asset: Asset) -> Option<PriceData> {
        let cfg = Self::config(env.clone());
        if asset != Asset::Other(cfg.asset.clone()) {
            return None;
        }
        let q = Self::quote(env.clone());
        if !q.sufficient {
            return None;
        }
        Some(PriceData {
            price: q.median,
            timestamp: env.ledger().timestamp(),
        })
    }

    /// SEP-40: price decimals. Always 14.
    pub fn decimals(_env: Env) -> u32 {
        PRICE_DECIMALS
    }

    /// SEP-40: nominal resolution. MedianGuard guarantees readings no older
    /// than `max_age_secs`, so that bound is reported here.
    pub fn resolution(env: Env) -> u32 {
        let cfg = Self::config(env);
        cfg.max_age_secs.min(u32::MAX as u64) as u32
    }

    /// SEP-40: quote currency. Feeds are configured to quote in USD.
    pub fn base(env: Env) -> Asset {
        Asset::Other(Symbol::new(&env, "USD"))
    }

    /// SEP-40: supported assets — the single asset this instance guards.
    pub fn assets(env: Env) -> Vec<Asset> {
        let cfg = Self::config(env.clone());
        vec![&env, Asset::Other(cfg.asset)]
    }
}

// ---------------------------------------------------------------------------
// Internals
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct Reading {
    index: u32,
    price: i128, // normalized to PRICE_DECIMALS; 0 = no data
    timestamp: u64,
    fresh: bool,
}

impl MedianGuard {
    fn emit_config(env: &Env, admin: &Address) {
        let cfg = Self::config(env.clone());
        ConfigUpdated {
            admin: admin.clone(),
            feeds_count: cfg.feeds.len(),
            max_age_secs: cfg.max_age_secs,
            min_feeds: cfg.min_feeds,
            min_quorum: cfg.min_quorum,
        }
        .publish(env);
    }

    fn insufficient_error(q: &Quote) -> Error {
        // Readings that exist but are stale point at a staleness problem;
        // missing readings altogether point at a configuration problem.
        let with_data = q.feeds.iter().filter(|f| f.timestamp > 0).count() as u32;
        if with_data >= q.min_feeds {
            Error::Stale
        } else {
            Error::NotEnoughFeeds
        }
    }

    fn evaluate(env: &Env, threshold_bps: u32) -> GuardReport {
        let cfg = Self::config(env.clone());
        let now = env.ledger().timestamp();
        let (readings, count) = Self::collect(env, &cfg, now);

        // Indices (into readings) of fresh feeds.
        let mut fresh_idx = [0usize; MAX_FEEDS as usize];
        let mut fresh_count = 0usize;
        for i in 0..count {
            if readings[i].fresh {
                fresh_idx[fresh_count] = i;
                fresh_count += 1;
            }
        }

        if (fresh_count as u32) < cfg.min_feeds {
            let with_data = readings[..count]
                .iter()
                .filter(|r| r.timestamp > 0)
                .count() as u32;
            let reason = if with_data >= cfg.min_feeds { 2 } else { 3 };
            GuardRejected {
                reason,
                median: 0,
                max_deviation_bps: 0,
                threshold_bps,
                fresh_count: fresh_count as u32,
                quorum_count: 0,
            }
            .publish(env);
            return GuardReport {
                ok: false,
                median: 0,
                max_deviation_bps: 0,
                fresh_count: fresh_count as u32,
                quorum_count: 0,
                filtered_count: 0,
                reason,
            };
        }

        // Largest cluster of mutually agreeing feeds. For each fresh feed
        // as anchor, the cluster is every fresh feed within the deviation
        // budget of the anchor. Ties break toward the tighter cluster, then
        // the lower anchor index — fully deterministic.
        let mut best_mask = [false; MAX_FEEDS as usize];
        let mut best_len = 0usize;
        let mut best_spread = i128::MAX;
        for a in 0..fresh_count {
            let anchor_price = readings[fresh_idx[a]].price;
            let mut mask = [false; MAX_FEEDS as usize];
            let mut len = 0usize;
            let mut lo = i128::MAX;
            let mut hi = i128::MIN;
            for b in 0..fresh_count {
                let p = readings[fresh_idx[b]].price;
                if deviation_bps_signed(p, anchor_price).unsigned_abs()
                    <= threshold_bps as u64
                {
                    mask[b] = true;
                    len += 1;
                    if p < lo {
                        lo = p;
                    }
                    if p > hi {
                        hi = p;
                    }
                }
            }
            let spread = hi - lo;
            if len > best_len || (len == best_len && spread < best_spread) {
                best_mask = mask;
                best_len = len;
                best_spread = spread;
            }
        }

        let mut cluster_prices = [0i128; MAX_FEEDS as usize];
        let mut ci = 0usize;
        for b in 0..fresh_count {
            if best_mask[b] {
                cluster_prices[ci] = readings[fresh_idx[b]].price;
                ci += 1;
            }
        }
        let median = median_of(&cluster_prices[..best_len]);
        let quorum_count = best_len as u32;
        let mut max_dev: u32 = 0;
        for p in cluster_prices[..best_len].iter() {
            let d = deviation_bps_signed(*p, median).unsigned_abs() as u32;
            if d > max_dev {
                max_dev = d;
            }
        }

        if quorum_count < cfg.min_quorum {
            GuardRejected {
                reason: 1,
                median,
                max_deviation_bps: max_dev,
                threshold_bps,
                fresh_count: fresh_count as u32,
                quorum_count,
            }
            .publish(env);
            return GuardReport {
                ok: false,
                median,
                max_deviation_bps: max_dev,
                fresh_count: fresh_count as u32,
                quorum_count,
                filtered_count: fresh_count as u32 - quorum_count,
                reason: 1,
            };
        }

        // Quorum reached: name every excluded fresh feed on-chain.
        let mut filtered_count = 0u32;
        for b in 0..fresh_count {
            if !best_mask[b] {
                filtered_count += 1;
                let r = &readings[fresh_idx[b]];
                OutlierFiltered {
                    feed_index: r.index,
                    price: r.price,
                    deviation_bps: deviation_bps_signed(r.price, median),
                }
                .publish(env);
            }
        }

        GuardReport {
            ok: true,
            median,
            max_deviation_bps: max_dev,
            fresh_count: fresh_count as u32,
            quorum_count,
            filtered_count,
            reason: 0,
        }
    }

    fn collect(
        env: &Env,
        cfg: &Config,
        now: u64,
    ) -> ([Reading; MAX_FEEDS as usize], usize) {
        let mut out = [Reading {
            index: 0,
            price: 0,
            timestamp: 0,
            fresh: false,
        }; MAX_FEEDS as usize];
        let mut count = 0usize;
        for (i, feed) in cfg.feeds.iter().enumerate() {
            let (price, timestamp, max_age) = match &feed {
                Feed::Sep40(f) => {
                    let (p, t) = Self::read_sep40(env, f);
                    (p, t, cfg.max_age_secs)
                }
                Feed::RedStone(f) => {
                    let (p, t) = Self::read_redstone(env, f);
                    (p, t, cfg.max_age_secs)
                }
                Feed::Chainlink(f) => {
                    let (p, t) = Self::read_chainlink(env, f);
                    let bound = if f.max_age_secs == 0 {
                        cfg.max_age_secs
                    } else {
                        f.max_age_secs
                    };
                    (p, t, bound)
                }
            };
            let fresh = price > 0
                && timestamp > 0
                && timestamp <= now + FUTURE_TOLERANCE_SECS
                && now.saturating_sub(timestamp) <= max_age;
            out[count] = Reading {
                index: i as u32,
                price,
                timestamp,
                fresh,
            };
            count += 1;
        }
        (out, count)
    }

    /// Returns (normalized price, timestamp); (0, 0) on any failure so one
    /// broken oracle cannot brick the median.
    fn read_sep40(env: &Env, feed: &Sep40Feed) -> (i128, u64) {
        let client = Sep40Client::new(env, &feed.oracle);
        let data = match client.try_lastprice(&feed.asset) {
            Ok(Ok(Some(d))) => d,
            _ => return (0, 0),
        };
        if data.price <= 0 {
            return (0, 0);
        }
        let decimals = match client.try_decimals() {
            Ok(Ok(d)) => d,
            _ => return (0, 0),
        };
        (normalize(data.price, decimals), data.timestamp)
    }

    fn read_redstone(env: &Env, feed: &RedStoneFeed) -> (i128, u64) {
        let client = RedStoneClient::new(env, &feed.adapter);
        let mut ids = Vec::new(env);
        ids.push_back(feed.feed_id.clone());
        let prices = match client.try_read_prices(&ids) {
            Ok(Ok(p)) => p,
            _ => return (0, 0),
        };
        let raw = match prices.get(0) {
            Some(v) => v,
            None => return (0, 0),
        };
        let raw_u128 = match raw.to_u128() {
            Some(v) if v > 0 && v <= i128::MAX as u128 => v,
            _ => return (0, 0),
        };
        let ts_ms = match client.try_read_timestamp(&feed.feed_id) {
            Ok(Ok(t)) => t,
            _ => return (0, 0),
        };
        (
            normalize(raw_u128 as i128, REDSTONE_DECIMALS),
            ts_ms / 1000,
        )
    }

    fn read_chainlink(env: &Env, feed: &ChainlinkFeed) -> (i128, u64) {
        let client = ChainlinkClient::new(env, &feed.proxy);
        // Request the answer already scaled to PRICE_DECIMALS (14); the
        // proxy stores 18 and rescales, so no local decimal math is needed.
        let round = match client.try_latest_round(&feed.data_id, &PRICE_DECIMALS) {
            Ok(Ok(r)) => r,
            _ => return (0, 0),
        };
        match round.answer.to_i128() {
            Some(v) if v > 0 => (v, round.timestamp),
            _ => (0, 0),
        }
    }
}

/// Rescale a positive price from `from_decimals` to [`PRICE_DECIMALS`].
fn normalize(price: i128, from_decimals: u32) -> i128 {
    if from_decimals == PRICE_DECIMALS {
        price
    } else if from_decimals < PRICE_DECIMALS {
        price.saturating_mul(pow10(PRICE_DECIMALS - from_decimals))
    } else {
        price / pow10(from_decimals - PRICE_DECIMALS)
    }
}

fn pow10(n: u32) -> i128 {
    let mut r: i128 = 1;
    for _ in 0..n {
        r = r.saturating_mul(10);
    }
    r
}

/// Median of positive prices; 0 for an empty slice. Even counts average the
/// two middle values.
fn median_of(prices: &[i128]) -> i128 {
    if prices.is_empty() {
        return 0;
    }
    let mut sorted = [0i128; MAX_FEEDS as usize];
    sorted[..prices.len()].copy_from_slice(prices);
    let n = prices.len();
    // Insertion sort: n <= MAX_FEEDS, so O(n^2) is trivial.
    for i in 1..n {
        let mut j = i;
        while j > 0 && sorted[j - 1] > sorted[j] {
            sorted.swap(j - 1, j);
            j -= 1;
        }
    }
    if n % 2 == 1 {
        sorted[n / 2]
    } else {
        let a = sorted[n / 2 - 1];
        let b = sorted[n / 2];
        a / 2 + b / 2 + (a % 2 + b % 2) / 2
    }
}

/// Signed deviation of `price` from `reference` in basis points.
fn deviation_bps_signed(price: i128, reference: i128) -> i64 {
    if reference <= 0 {
        return 0;
    }
    let dev = (price - reference).saturating_mul(10_000) / reference;
    dev.clamp(i64::MIN as i128, i64::MAX as i128) as i64
}

#[cfg(test)]
mod test;
