use super::*;
use soroban_sdk::testutils::{Address as _, Events as _, Ledger as _};
use soroban_sdk::{contract, contractimpl, symbol_short, Env, String};

// ---------------------------------------------------------------------------
// Mock oracles (in-test doubles; the deployable one lives in mock-oracle/)
// ---------------------------------------------------------------------------

#[contract]
pub struct MockSep40;

#[contractimpl]
impl MockSep40 {
    pub fn set(env: Env, price: i128, timestamp: u64, decimals: u32) {
        let s = env.storage().instance();
        s.set(&symbol_short!("price"), &price);
        s.set(&symbol_short!("ts"), &timestamp);
        s.set(&symbol_short!("dec"), &decimals);
    }
    pub fn lastprice(env: Env, _asset: Asset) -> Option<PriceData> {
        let s = env.storage().instance();
        let price: i128 = s.get(&symbol_short!("price")).unwrap_or(0);
        if price == 0 {
            return None;
        }
        Some(PriceData {
            price,
            timestamp: s.get(&symbol_short!("ts")).unwrap_or(0),
        })
    }
    pub fn decimals(env: Env) -> u32 {
        env.storage()
            .instance()
            .get(&symbol_short!("dec"))
            .unwrap_or(14)
    }
}

#[contract]
pub struct MockRedStone;

#[contractimpl]
impl MockRedStone {
    pub fn set(env: Env, price_8dp: u128, timestamp_ms: u64) {
        let s = env.storage().instance();
        s.set(&symbol_short!("price"), &price_8dp);
        s.set(&symbol_short!("ts"), &timestamp_ms);
    }
    pub fn read_prices(env: Env, _feed_ids: Vec<String>) -> Vec<soroban_sdk::U256> {
        let price: u128 = env
            .storage()
            .instance()
            .get(&symbol_short!("price"))
            .unwrap_or(0);
        let mut out = Vec::new(&env);
        out.push_back(soroban_sdk::U256::from_u128(&env, price));
        out
    }
    pub fn read_timestamp(env: Env, _feed_id: String) -> u64 {
        env.storage()
            .instance()
            .get(&symbol_short!("ts"))
            .unwrap_or(0)
    }
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

const NOW: u64 = 1_800_000_000;
/// $44,700.00 at 14 decimals.
const P_44700: i128 = 44_700 * 100_000_000_000_000;
const DOLLAR: i128 = 100_000_000_000_000;

fn sep40_feed(env: &Env, price: i128, timestamp: u64, decimals: u32) -> Feed {
    let id = env.register(MockSep40, ());
    MockSep40Client::new(env, &id).set(&price, &timestamp, &decimals);
    Feed::Sep40(Sep40Feed {
        oracle: id,
        asset: Asset::Other(symbol_short!("BTC")),
    })
}

fn redstone_feed(env: &Env, price_8dp: u128, timestamp_ms: u64) -> Feed {
    let id = env.register(MockRedStone, ());
    MockRedStoneClient::new(env, &id).set(&price_8dp, &timestamp_ms);
    Feed::RedStone(RedStoneFeed {
        adapter: id,
        feed_id: String::from_str(env, "BTC"),
    })
}

fn deploy(
    env: &Env,
    feeds: Vec<Feed>,
    max_age: u64,
    min_feeds: u32,
    min_quorum: u32,
) -> MedianGuardClient<'_> {
    env.ledger().set_timestamp(NOW);
    let admin = Address::generate(env);
    let id = env.register(
        MedianGuard,
        (admin, symbol_short!("BTC"), feeds, max_age, min_feeds, min_quorum),
    );
    MedianGuardClient::new(env, &id)
}

/// $44,650 / $44,700 / $44,750, all fresh, 14 decimals.
fn feeds3(env: &Env) -> Vec<Feed> {
    let mut feeds = Vec::new(env);
    feeds.push_back(sep40_feed(env, P_44700 - 50 * DOLLAR, NOW - 60, 14));
    feeds.push_back(sep40_feed(env, P_44700, NOW - 60, 14));
    feeds.push_back(sep40_feed(env, P_44700 + 50 * DOLLAR, NOW - 60, 14));
    feeds
}

// ---------------------------------------------------------------------------
// Median basics
// ---------------------------------------------------------------------------

#[test]
fn median_odd_count() {
    let env = Env::default();
    let client = deploy(&env, feeds3(&env), 3600, 2, 2);
    assert_eq!(client.median_price(), P_44700);
    let q = client.quote();
    assert_eq!(q.fresh_count, 3);
    assert!(q.sufficient);
    assert_eq!(q.median, P_44700);
}

#[test]
fn median_even_count_averages_middle_two() {
    let env = Env::default();
    let mut feeds = Vec::new(&env);
    for dollars in [100i128, 200, 300, 400] {
        feeds.push_back(sep40_feed(&env, dollars * DOLLAR, NOW - 10, 14));
    }
    let client = deploy(&env, feeds, 3600, 2, 2);
    assert_eq!(client.median_price(), 250 * DOLLAR);
}

#[test]
fn normalizes_decimals_mismatch_7_8_14() {
    let env = Env::default();
    let mut feeds = Vec::new(&env);
    // SEP-40 at 7 decimals: $44,700.0000000
    feeds.push_back(sep40_feed(&env, 447_000_000_000, NOW - 30, 7));
    // RedStone at 8 decimals: $44,700.00000000, millisecond timestamp.
    feeds.push_back(redstone_feed(&env, 4_470_000_000_000, (NOW - 30) * 1000));
    // SEP-40 at 14 decimals.
    feeds.push_back(sep40_feed(&env, P_44700, NOW - 30, 14));
    // SEP-40 at 6 decimals.
    feeds.push_back(sep40_feed(&env, 44_700_000_000, NOW - 30, 6));
    let client = deploy(&env, feeds, 3600, 4, 4);
    assert_eq!(client.median_price(), P_44700);
    assert_eq!(client.guard(&0), P_44700);
}

// ---------------------------------------------------------------------------
// Quorum outlier trimming
// ---------------------------------------------------------------------------

#[test]
fn guard_passes_within_budget() {
    let env = Env::default();
    let client = deploy(&env, feeds3(&env), 3600, 2, 2);
    // Spread is +/-50 on 44,700 ≈ 11 bps; a 25 bps budget passes.
    assert_eq!(client.guard(&25), P_44700);
    let report = client.check(&25);
    assert!(report.ok);
    assert_eq!(report.reason, 0);
    assert_eq!(report.quorum_count, 3);
    assert_eq!(report.filtered_count, 0);
}

#[test]
fn single_outlier_is_trimmed_not_blocking() {
    let env = Env::default();
    let mut feeds = Vec::new(&env);
    feeds.push_back(sep40_feed(&env, P_44700, NOW - 10, 14));
    feeds.push_back(sep40_feed(&env, P_44700 + 10 * DOLLAR, NOW - 10, 14));
    // Third feed flash-spikes 10% — manipulated or broken.
    feeds.push_back(sep40_feed(&env, P_44700 * 110 / 100, NOW - 10, 14));
    let client = deploy(&env, feeds, 3600, 2, 2);

    // Quorum of 2 honest feeds agrees within 100 bps: guard passes with the
    // honest cluster median instead of DoS-ing every consumer.
    let price = client.guard(&100);
    assert_eq!(price, P_44700 + 5 * DOLLAR);
    let report = client.check(&100);
    assert!(report.ok);
    assert_eq!(report.quorum_count, 2);
    assert_eq!(report.filtered_count, 1);
    // OutlierFiltered event was emitted.
    assert!(!env.events().all().events().is_empty());
}

#[test]
fn divergence_when_agreeing_feeds_below_quorum() {
    let env = Env::default();
    let mut feeds = Vec::new(&env);
    // Three feeds, pairwise >100 bps apart: no cluster of 2 agrees.
    feeds.push_back(sep40_feed(&env, P_44700, NOW - 10, 14));
    feeds.push_back(sep40_feed(&env, P_44700 * 102 / 100, NOW - 10, 14));
    feeds.push_back(sep40_feed(&env, P_44700 * 98 / 100, NOW - 10, 14));
    let client = deploy(&env, feeds, 3600, 2, 2);
    assert_eq!(client.try_guard(&100), Err(Ok(Error::Divergence)));
    let report = client.check(&100);
    assert!(!report.ok);
    assert_eq!(report.reason, 1);
    assert_eq!(report.quorum_count, 1);
}

#[test]
fn stricter_quorum_rejects_single_outlier() {
    let env = Env::default();
    let mut feeds = Vec::new(&env);
    feeds.push_back(sep40_feed(&env, P_44700, NOW - 10, 14));
    feeds.push_back(sep40_feed(&env, P_44700, NOW - 10, 14));
    feeds.push_back(sep40_feed(&env, P_44700 * 110 / 100, NOW - 10, 14));
    // min_quorum = 3 of 3: one outlier is enough to block.
    let client = deploy(&env, feeds, 3600, 2, 3);
    assert_eq!(client.try_guard(&100), Err(Ok(Error::Divergence)));
}

// ---------------------------------------------------------------------------
// Staleness / availability
// ---------------------------------------------------------------------------

#[test]
fn stale_feeds_are_excluded_from_median() {
    let env = Env::default();
    let mut feeds = Vec::new(&env);
    feeds.push_back(sep40_feed(&env, P_44700, NOW - 60, 14));
    feeds.push_back(sep40_feed(&env, P_44700, NOW - 60, 14));
    // Wildly wrong but 2 hours old with a 1-hour max age: must be ignored.
    feeds.push_back(sep40_feed(&env, P_44700 * 2, NOW - 7200, 14));
    let client = deploy(&env, feeds, 3600, 2, 2);

    let q = client.quote();
    assert_eq!(q.fresh_count, 2);
    assert!(!q.feeds.get(2).unwrap().fresh);
    assert_eq!(client.guard(&10), P_44700);
}

#[test]
fn stale_quorum_fails_with_stale_error() {
    let env = Env::default();
    let mut feeds = Vec::new(&env);
    feeds.push_back(sep40_feed(&env, P_44700, NOW - 60, 14));
    feeds.push_back(sep40_feed(&env, P_44700, NOW - 7200, 14));
    feeds.push_back(sep40_feed(&env, P_44700, NOW - 7200, 14));
    let client = deploy(&env, feeds, 3600, 2, 2);
    assert_eq!(client.try_median_price(), Err(Ok(Error::Stale)));
    assert_eq!(client.try_guard(&100), Err(Ok(Error::Stale)));
    assert_eq!(client.check(&100).reason, 2);
}

#[test]
fn missing_feeds_fail_with_not_enough() {
    let env = Env::default();
    let mut feeds = Vec::new(&env);
    feeds.push_back(sep40_feed(&env, P_44700, NOW - 60, 14));
    feeds.push_back(sep40_feed(&env, 0, 0, 14)); // returns no data
    let client = deploy(&env, feeds, 3600, 2, 2);
    assert_eq!(client.try_median_price(), Err(Ok(Error::NotEnoughFeeds)));
    assert_eq!(client.check(&100).reason, 3);
}

#[test]
fn broken_oracle_does_not_brick_median() {
    let env = Env::default();
    let mut feeds = Vec::new(&env);
    feeds.push_back(sep40_feed(&env, P_44700, NOW - 60, 14));
    feeds.push_back(sep40_feed(&env, P_44700, NOW - 60, 14));
    // Points at an address with no contract behind it.
    feeds.push_back(Feed::Sep40(Sep40Feed {
        oracle: Address::generate(&env),
        asset: Asset::Other(symbol_short!("BTC")),
    }));
    let client = deploy(&env, feeds, 3600, 2, 2);
    assert_eq!(client.guard(&10), P_44700);
}

// ---------------------------------------------------------------------------
// SEP-40 drop-in
// ---------------------------------------------------------------------------

#[test]
fn sep40_drop_in_interface() {
    let env = Env::default();
    let client = deploy(&env, feeds3(&env), 3600, 2, 2);
    let data = client
        .lastprice(&Asset::Other(symbol_short!("BTC")))
        .unwrap();
    assert_eq!(data.price, P_44700);
    assert_eq!(data.timestamp, NOW);
    assert_eq!(client.decimals(), 14);
    assert_eq!(client.base(), Asset::Other(symbol_short!("USD")));
    assert_eq!(client.assets().len(), 1);
    // Wrong asset → None, like any SEP-40 oracle.
    assert!(client
        .lastprice(&Asset::Other(symbol_short!("ETH")))
        .is_none());
}

#[test]
fn sep40_lastprice_none_when_stale() {
    let env = Env::default();
    let mut feeds = Vec::new(&env);
    feeds.push_back(sep40_feed(&env, P_44700, NOW - 7200, 14));
    feeds.push_back(sep40_feed(&env, P_44700, NOW - 7200, 14));
    let client = deploy(&env, feeds, 3600, 2, 2);
    assert!(client
        .lastprice(&Asset::Other(symbol_short!("BTC")))
        .is_none());
}

// ---------------------------------------------------------------------------
// Admin / reporting
// ---------------------------------------------------------------------------

#[test]
fn admin_can_reconfigure_and_events_fire() {
    let env = Env::default();
    env.mock_all_auths();
    let client = deploy(&env, feeds3(&env), 3600, 2, 2);

    client.set_params(&1800, &3, &2);
    assert_eq!(env.events().all().events().len(), 1); // ConfigUpdated
    let cfg = client.config();
    assert_eq!(cfg.max_age_secs, 1800);
    assert_eq!(cfg.min_feeds, 3);
    assert_eq!(cfg.min_quorum, 2);

    let mut feeds = Vec::new(&env);
    feeds.push_back(sep40_feed(&env, P_44700, NOW - 5, 14));
    client.set_feeds(&feeds);
    assert_eq!(env.events().all().events().len(), 1); // ConfigUpdated
    assert_eq!(client.config().feeds.len(), 1);
}

#[test]
fn non_admin_cannot_reconfigure() {
    let env = Env::default();
    let client = deploy(&env, feeds3(&env), 3600, 2, 2);
    assert!(client.try_set_params(&1800, &3, &2).is_err());
}

#[test]
fn quote_reports_deviation_per_feed() {
    let env = Env::default();
    let client = deploy(&env, feeds3(&env), 3600, 2, 2);
    let q = client.quote();
    assert_eq!(q.feeds.get(0).unwrap().deviation_bps, -11);
    assert_eq!(q.feeds.get(1).unwrap().deviation_bps, 0);
    assert_eq!(q.feeds.get(2).unwrap().deviation_bps, 11);
    assert_eq!(q.feeds.get(0).unwrap().age_secs, 60);
}
