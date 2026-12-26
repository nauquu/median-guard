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

// ---------------------------------------------------------------------------
// Property / edge tests
//
// Randomized cases use a fixed-seed xorshift64* generator written here, so
// every run exercises exactly the same inputs (no external proptest crate,
// no nondeterminism in CI) while still covering input combinations no
// hand-written case list would enumerate.
// ---------------------------------------------------------------------------

struct Rng(u64);

impl Rng {
    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }
    /// Uniform-ish value in `0..n` (modulo bias is irrelevant for tests).
    fn below(&mut self, n: u64) -> u64 {
        self.next_u64() % n
    }
}

/// Like `sep40_feed`, but also returns the mock's address so a test can
/// mutate the reading between calls.
fn sep40_mock(env: &Env, price: i128, timestamp: u64, decimals: u32) -> (Address, Feed) {
    let id = env.register(MockSep40, ());
    MockSep40Client::new(env, &id).set(&price, &timestamp, &decimals);
    let feed = Feed::Sep40(Sep40Feed {
        oracle: id.clone(),
        asset: Asset::Other(symbol_short!("BTC")),
    });
    (id, feed)
}

fn set_mock(env: &Env, id: &Address, price: i128, timestamp: u64) {
    MockSep40Client::new(env, id).set(&price, &timestamp, &14);
}

#[test]
fn prop_median_permutation_invariant_bounded_and_monotone() {
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    for _ in 0..512 {
        let n = 1 + rng.below(9) as usize; // 1..=9 feeds, odd and even
        let mut prices = [0i128; 9];
        for p in prices[..n].iter_mut() {
            // Mix of even/odd raw values so the even-count averaging
            // remainder path is exercised too.
            *p = (1 + rng.below(1_000_000) as i128) * DOLLAR + rng.below(97) as i128;
        }
        let median = median_of(&prices[..n]);

        // Bounded by the extremes; for odd counts it is an actual reading.
        let lo = *prices[..n].iter().min().unwrap();
        let hi = *prices[..n].iter().max().unwrap();
        assert!(lo <= median && median <= hi);
        if n % 2 == 1 {
            assert!(prices[..n].contains(&median));
        }

        // Permutation invariance: reversal, rotation, and a seeded shuffle
        // must all yield the identical median.
        let mut perm = prices;
        perm[..n].reverse();
        assert_eq!(median_of(&perm[..n]), median);
        perm[..n].rotate_left(n / 2);
        assert_eq!(median_of(&perm[..n]), median);
        for i in (1..n).rev() {
            let j = rng.below(i as u64 + 1) as usize;
            perm.swap(i, j);
        }
        assert_eq!(median_of(&perm[..n]), median);

        // Monotonicity: raising any single feed can never lower the median.
        for i in 0..n {
            let mut bumped = prices;
            bumped[i] += (1 + rng.below(1_000) as i128) * DOLLAR;
            assert!(median_of(&bumped[..n]) >= median);
        }
    }
}

#[test]
fn prop_median_translation_and_scaling_exact() {
    let mut rng = Rng(0x243f_6a88_85a3_08d3);
    for _ in 0..256 {
        let n = 1 + rng.below(8) as usize;
        // Even raw values: then the even-count average is exact and both
        // properties below hold with no rounding slack.
        let mut prices = [0i128; 8];
        for p in prices[..n].iter_mut() {
            *p = (1 + rng.below(100_000) as i128) * 2 * DOLLAR;
        }
        let median = median_of(&prices[..n]);

        // Translating every feed by an even amount translates the median.
        let shift = rng.below(1_000_000) as i128 * 2 * DOLLAR;
        let mut shifted = prices;
        for p in shifted[..n].iter_mut() {
            *p += shift;
        }
        assert_eq!(median_of(&shifted[..n]), median + shift);

        // Scaling every feed by k scales the median by k.
        let k = [2i128, 3, 10][rng.below(3) as usize];
        let mut scaled = prices;
        for p in scaled[..n].iter_mut() {
            *p *= k;
        }
        assert_eq!(median_of(&scaled[..n]), median * k);
    }
}

#[test]
fn prop_guard_ok_iff_agreeing_quorum_reaches_min_quorum() {
    // Five mutable feeds; each iteration draws fresh prices, a deviation
    // budget, and a quorum requirement, then checks the contract against an
    // independent recomputation of the documented clustering rule: a feed
    // joins an anchor's cluster when |deviation(feed, anchor)| <= budget
    // (integer bps, truncating toward zero); the largest cluster wins, ties
    // break toward the tighter spread, then the lower anchor index; the
    // guard passes iff that cluster has at least min_quorum members.
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().set_timestamp(NOW);
    let mut ids = [None, None, None, None, None];
    let mut feeds = Vec::new(&env);
    for slot in ids.iter_mut() {
        let (id, feed) = sep40_mock(&env, P_44700, NOW - 10, 14);
        *slot = Some(id);
        feeds.push_back(feed);
    }
    let client = deploy(&env, feeds, 3600, 2, 2);

    let budgets = [0u32, 10, 25, 50, 100, 250, 500, 1000];
    let mut rng = Rng(0x4528_21e6_38d0_1377);
    for _ in 0..256 {
        // Prices $8,000..$12,000 in whole dollars around a $10,000 base, so
        // bps deviations land on both sides of every budget above.
        let mut prices = [0i128; 5];
        for (i, p) in prices.iter_mut().enumerate() {
            let offset_bps = rng.below(4001) as i128 - 2000;
            *p = DOLLAR * (10_000 + offset_bps);
            set_mock(&env, ids[i].as_ref().unwrap(), *p, NOW - 10);
        }
        let budget = budgets[rng.below(budgets.len() as u64) as usize];
        let min_quorum = 1 + rng.below(5) as u32; // 1..=5
        client.set_params(&3600, &2, &min_quorum);

        // Independent oracle for the clustering rule.
        let dev = |price: i128, reference: i128| (price - reference) * 10_000 / reference;
        let mut best = [false; 5];
        let mut best_len = 0usize;
        let mut best_spread = i128::MAX;
        for a in 0..5 {
            let mut mask = [false; 5];
            let mut len = 0usize;
            let (mut lo, mut hi) = (i128::MAX, i128::MIN);
            for b in 0..5 {
                if dev(prices[b], prices[a]).unsigned_abs() <= budget as u128 {
                    mask[b] = true;
                    len += 1;
                    lo = lo.min(prices[b]);
                    hi = hi.max(prices[b]);
                }
            }
            if len > best_len || (len == best_len && hi - lo < best_spread) {
                best = mask;
                best_len = len;
                best_spread = hi - lo;
            }
        }
        let mut cluster = [0i128; 5];
        let mut ci = 0usize;
        for b in 0..5 {
            if best[b] {
                cluster[ci] = prices[b];
                ci += 1;
            }
        }
        // Whole-dollar prices are even, so the even-count average is exact.
        cluster[..best_len].sort_unstable();
        let expected_median = if best_len % 2 == 1 {
            cluster[best_len / 2]
        } else {
            (cluster[best_len / 2 - 1] + cluster[best_len / 2]) / 2
        };
        let expected_max_dev = cluster[..best_len]
            .iter()
            .map(|p| dev(*p, expected_median).unsigned_abs() as u32)
            .max()
            .unwrap();
        let expected_ok = best_len as u32 >= min_quorum;

        let report = client.check(&budget);
        assert_eq!(report.ok, expected_ok);
        assert_eq!(report.reason, if expected_ok { 0 } else { 1 });
        assert_eq!(report.fresh_count, 5);
        assert_eq!(report.quorum_count, best_len as u32);
        assert_eq!(report.filtered_count, 5 - best_len as u32);
        assert_eq!(report.median, expected_median);
        assert_eq!(report.max_deviation_bps, expected_max_dev);
        if expected_ok {
            assert_eq!(client.guard(&budget), expected_median);
        } else {
            assert_eq!(client.try_guard(&budget), Err(Ok(Error::Divergence)));
        }
    }
}

#[test]
fn bps_boundary_exact_at_threshold_and_one_over() {
    // $9,900 / $10,000 / $10,100: deviations from the middle feed are
    // exactly -100 / +100 bps. With min_quorum = 3 the whole set must
    // cluster, so the boundary is observable with no slack.
    let env = Env::default();
    let mut feeds = Vec::new(&env);
    for dollars in [9_900i128, 10_000, 10_100] {
        feeds.push_back(sep40_feed(&env, dollars * DOLLAR, NOW - 10, 14));
    }
    let client = deploy(&env, feeds, 3600, 2, 3);
    // Exactly at the budget: passes, all three in the cluster.
    assert_eq!(client.guard(&100), 10_000 * DOLLAR);
    let report = client.check(&100);
    assert!(report.ok);
    assert_eq!(report.quorum_count, 3);
    assert_eq!(report.max_deviation_bps, 100);
    // One bp under: the outer feeds no longer agree with the middle one,
    // the best cluster is 2 of 3, and quorum 3 blocks.
    assert_eq!(client.try_guard(&99), Err(Ok(Error::Divergence)));
    let report = client.check(&99);
    assert!(!report.ok);
    assert_eq!(report.quorum_count, 2);

    // One dollar further out (+101 bps from the middle) fails even at the
    // 100 bps budget that just passed.
    let mut feeds = Vec::new(&env);
    for dollars in [9_900i128, 10_000, 10_101] {
        feeds.push_back(sep40_feed(&env, dollars * DOLLAR, NOW - 10, 14));
    }
    let client = deploy(&env, feeds, 3600, 2, 3);
    assert_eq!(client.try_guard(&100), Err(Ok(Error::Divergence)));
    assert_eq!(client.check(&100).quorum_count, 2);
}

#[test]
fn stale_boundary_max_age_exact_and_future_tolerance_exact() {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().set_timestamp(NOW);
    // A and B sit exactly at max_age (fresh); C is one second past it and
    // wildly wrong (must be excluded, not averaged in).
    let (a, feed_a) = sep40_mock(&env, P_44700, NOW - 3600, 14);
    let (b, feed_b) = sep40_mock(&env, P_44700, NOW - 3600, 14);
    let (c, feed_c) = sep40_mock(&env, P_44700 * 2, NOW - 3601, 14);
    let mut feeds = Vec::new(&env);
    feeds.push_back(feed_a);
    feeds.push_back(feed_b);
    feeds.push_back(feed_c);
    let client = deploy(&env, feeds, 3600, 2, 2);

    let q = client.quote();
    assert_eq!(q.fresh_count, 2);
    assert!(q.feeds.get(0).unwrap().fresh);
    assert_eq!(q.feeds.get(0).unwrap().age_secs, 3600);
    assert!(!q.feeds.get(2).unwrap().fresh);
    assert_eq!(q.feeds.get(2).unwrap().age_secs, 3601);
    assert_eq!(client.guard(&0), P_44700);

    // Future timestamps: exactly +60s of clock skew is still fresh,
    // +61s is not, even though its "age" saturates to 0.
    set_mock(&env, &a, P_44700, NOW + 60);
    set_mock(&env, &b, P_44700, NOW + 61);
    set_mock(&env, &c, P_44700, NOW - 10);
    let q = client.quote();
    assert!(q.feeds.get(0).unwrap().fresh);
    assert!(!q.feeds.get(1).unwrap().fresh);
    assert_eq!(q.fresh_count, 2);
    assert_eq!(client.guard(&0), P_44700);

    // max_age = 0: only a reading stamped exactly now is fresh.
    client.set_params(&0, &2, &2);
    set_mock(&env, &a, P_44700, NOW);
    set_mock(&env, &b, P_44700, NOW - 1);
    set_mock(&env, &c, P_44700, NOW);
    let q = client.quote();
    assert_eq!(q.fresh_count, 2);
    assert!(!q.feeds.get(1).unwrap().fresh);
    assert_eq!(client.guard(&0), P_44700);
}

#[test]
fn min_quorum_above_feed_count_never_passes_but_median_works() {
    // Misconfiguration the constructor accepts: min_quorum (5) exceeds the
    // number of configured feeds (3). The guard must fail closed with
    // Divergence at any budget, while the median / SEP-40 tier (which do
    // not consult min_quorum) keep working.
    let env = Env::default();
    let client = deploy(&env, feeds3(&env), 3600, 2, 5);
    assert_eq!(client.median_price(), P_44700);
    assert!(client
        .lastprice(&Asset::Other(symbol_short!("BTC")))
        .is_some());
    assert_eq!(client.try_guard(&10_000), Err(Ok(Error::Divergence)));
    let report = client.check(&10_000);
    assert!(!report.ok);
    assert_eq!(report.reason, 1);
    assert_eq!(report.quorum_count, 3);
    assert_eq!(report.filtered_count, 0);
}

#[test]
fn overflow_adjacent_prices_normalize_and_median_without_panicking() {
    // Even-count median at the top of i128: a naive (a + b) / 2 would
    // overflow; the split-halves average must not.
    assert_eq!(median_of(&[i128::MAX - 1, i128::MAX]), i128::MAX - 1);
    assert_eq!(median_of(&[i128::MAX, i128::MAX]), i128::MAX);

    let env = Env::default();
    let mut feeds = Vec::new(&env);
    // 7-decimal price whose 10^7 upscale would overflow i128: normalization
    // saturates to i128::MAX instead of wrapping or panicking.
    feeds.push_back(sep40_feed(
        &env,
        i128::MAX / 10_000_000 + 1,
        NOW - 10,
        7,
    ));
    feeds.push_back(sep40_feed(&env, i128::MAX, NOW - 10, 14));
    feeds.push_back(sep40_feed(&env, P_44700, NOW - 10, 14));
    let client = deploy(&env, feeds, 3600, 2, 2);

    let q = client.quote();
    assert_eq!(q.fresh_count, 3);
    assert_eq!(q.feeds.get(0).unwrap().price, i128::MAX);
    assert_eq!(q.median, i128::MAX);
    // The two saturated feeds agree exactly; the honest feed is the outlier
    // here. Its deviation saturates instead of overflowing: the raw
    // (price - MAX) * 10_000 saturates to i128::MIN, and MIN / MAX = -1.
    assert_eq!(q.feeds.get(2).unwrap().deviation_bps, -1);
    assert_eq!(client.guard(&0), i128::MAX);
    let report = client.check(&0);
    assert!(report.ok);
    assert_eq!(report.quorum_count, 2);
    assert_eq!(report.filtered_count, 1);
}

#[test]
fn extreme_decimals_and_tiny_prices() {
    let env = Env::default();
    // 18-decimal feeds downscale to 14 with truncation of the remainder.
    let mut feeds = Vec::new(&env);
    feeds.push_back(sep40_feed(&env, P_44700 * 10_000 + 9_999, NOW - 10, 18));
    feeds.push_back(sep40_feed(&env, P_44700, NOW - 10, 14));
    // A 100-decimal feed downscales by a saturating 10^86, yielding 0, so
    // it is treated as no data and excluded rather than poisoning the set.
    feeds.push_back(sep40_feed(&env, i128::MAX / 2, NOW - 10, 100));
    let client = deploy(&env, feeds, 3600, 2, 2);
    let q = client.quote();
    assert_eq!(q.feeds.get(0).unwrap().price, P_44700);
    assert_eq!(q.feeds.get(2).unwrap().price, 0);
    assert!(!q.feeds.get(2).unwrap().fresh);
    assert_eq!(q.fresh_count, 2);
    assert_eq!(client.guard(&0), P_44700);

    // Tiny raw prices (1/2/3 units of 10^-14 USD): bps math still exact.
    // Deviations from the middle reading are exactly -5000/+5000 bps.
    let mut feeds = Vec::new(&env);
    for price in [1i128, 2, 3] {
        feeds.push_back(sep40_feed(&env, price, NOW - 10, 14));
    }
    let client = deploy(&env, feeds, 3600, 2, 3);
    assert_eq!(client.median_price(), 2);
    assert_eq!(client.guard(&5000), 2);
    assert_eq!(client.try_guard(&4999), Err(Ok(Error::Divergence)));
}

#[test]
fn guard_cluster_tie_break_is_deterministic_first_cluster_wins() {
    // Two disjoint agreeing pairs with identical size and identical spread:
    // $10,000/$10,100 and $20,000/$20,100 at a 100 bps budget. The cluster
    // anchored at the lower feed index wins, so feed order decides between
    // exactly tied clusters (the all-fresh quote median does not care).
    let env = Env::default();
    let mut feed_list = [None, None, None, None];
    for (i, dollars) in [10_000i128, 10_100, 20_000, 20_100].iter().enumerate() {
        let (_, feed) = sep40_mock(&env, dollars * DOLLAR, NOW - 10, 14);
        feed_list[i] = Some(feed);
    }
    let mut feeds = Vec::new(&env);
    for feed in feed_list.iter() {
        feeds.push_back(feed.clone().unwrap());
    }
    let client = deploy(&env, feeds, 3600, 2, 2);
    assert_eq!(client.quote().median, 15_050 * DOLLAR);
    assert_eq!(client.guard(&100), 10_050 * DOLLAR);
    let report = client.check(&100);
    assert_eq!(report.quorum_count, 2);
    assert_eq!(report.filtered_count, 2);

    // Same readings, reversed feed order: quote median unchanged, but the
    // tied cluster that now anchors first is the $20k pair.
    let mut feeds = Vec::new(&env);
    for feed in feed_list.iter().rev() {
        feeds.push_back(feed.clone().unwrap());
    }
    let client = deploy(&env, feeds, 3600, 2, 2);
    assert_eq!(client.quote().median, 15_050 * DOLLAR);
    assert_eq!(client.guard(&100), 20_050 * DOLLAR);
}

#[test]
fn quote_and_guard_permutation_invariant_without_ties() {
    // One clear agreeing cluster plus one outlier: reordering the feeds
    // changes nothing observable except outlier feed indices in events.
    let env = Env::default();
    let mut feed_list = [None, None, None, None];
    for (i, dollars) in [44_650i128, 44_700, 44_750, 90_000].iter().enumerate() {
        let (_, feed) = sep40_mock(&env, dollars * DOLLAR, NOW - 10, 14);
        feed_list[i] = Some(feed);
    }
    for order in [[0usize, 1, 2, 3], [3, 2, 0, 1], [2, 3, 1, 0]] {
        let mut feeds = Vec::new(&env);
        for i in order {
            feeds.push_back(feed_list[i].clone().unwrap());
        }
        let client = deploy(&env, feeds, 3600, 2, 2);
        assert_eq!(client.quote().median, 44_725 * DOLLAR);
        assert_eq!(client.guard(&100), P_44700);
        let report = client.check(&100);
        assert!(report.ok);
        assert_eq!(report.quorum_count, 3);
        assert_eq!(report.filtered_count, 1);
    }
}

#[test]
fn invalid_params_and_oversized_feed_list_rejected() {
    let env = Env::default();
    env.mock_all_auths();
    let client = deploy(&env, feeds3(&env), 3600, 2, 2);

    // Zero min_feeds / min_quorum are rejected and leave config untouched.
    assert_eq!(
        client.try_set_params(&3600, &0, &2),
        Err(Ok(Error::InvalidConfig))
    );
    assert_eq!(
        client.try_set_params(&3600, &2, &0),
        Err(Ok(Error::InvalidConfig))
    );
    let cfg = client.config();
    assert_eq!(cfg.max_age_secs, 3600);
    assert_eq!(cfg.min_feeds, 2);
    assert_eq!(cfg.min_quorum, 2);

    // MAX_FEEDS is a hard cap: 17 feeds rejected, exactly 16 accepted and
    // fully functional.
    let one = sep40_feed(&env, P_44700, NOW - 10, 14);
    let mut feeds = Vec::new(&env);
    for _ in 0..17 {
        feeds.push_back(one.clone());
    }
    assert_eq!(
        client.try_set_feeds(&feeds),
        Err(Ok(Error::InvalidConfig))
    );
    assert_eq!(client.config().feeds.len(), 3);

    let mut feeds = Vec::new(&env);
    for _ in 0..16 {
        feeds.push_back(one.clone());
    }
    client.set_feeds(&feeds);
    assert_eq!(client.config().feeds.len(), 16);
    assert_eq!(client.quote().fresh_count, 16);
    assert_eq!(client.guard(&0), P_44700);
    assert_eq!(client.check(&0).quorum_count, 16);
}

// ---------------------------------------------------------------------------
// Chainlink feed (heartbeat-aware per-feed max age)
// ---------------------------------------------------------------------------

#[contract]
pub struct MockChainlink;

#[contractimpl]
impl MockChainlink {
    pub fn set(env: Env, price_14dp: i128, timestamp: u64) {
        let s = env.storage().instance();
        s.set(&symbol_short!("price"), &price_14dp);
        s.set(&symbol_short!("ts"), &timestamp);
    }
    pub fn latest_round(
        env: Env,
        _data_id: BytesN<32>,
        _decimals: u32,
    ) -> Result<ChainlinkRound, ChainlinkError> {
        let s = env.storage().instance();
        let price: i128 = s.get(&symbol_short!("price")).unwrap_or(0);
        if price == 0 {
            return Err(ChainlinkError::NoDataPresent);
        }
        Ok(ChainlinkRound {
            answer: soroban_sdk::I256::from_i128(&env, price),
            round_id: 1,
            timestamp: s.get(&symbol_short!("ts")).unwrap_or(0),
        })
    }
}

fn chainlink_feed(env: &Env, price: i128, timestamp: u64, max_age: u64) -> Feed {
    let id = env.register(MockChainlink, ());
    MockChainlinkClient::new(env, &id).set(&price, &timestamp);
    Feed::Chainlink(ChainlinkFeed {
        proxy: id,
        data_id: BytesN::from_array(env, &[7u8; 32]),
        max_age_secs: max_age,
    })
}

#[test]
fn chainlink_heartbeat_age_fresh_beyond_instance_bound() {
    // Instance bound 2h; Chainlink reading 3.3h old with 24h heartbeat
    // bound must count fresh alongside two fast SEP-40 feeds.
    let env = Env::default();
    let mut feeds = Vec::new(&env);
    feeds.push_back(sep40_feed(&env, P_44700 - 50 * DOLLAR, NOW - 60, 14));
    feeds.push_back(sep40_feed(&env, P_44700 + 50 * DOLLAR, NOW - 60, 14));
    feeds.push_back(chainlink_feed(&env, P_44700, NOW - 11_741, 86_400));
    let client = deploy(&env, feeds, 7_200, 3, 2);
    let q = client.quote();
    assert_eq!(q.fresh_count, 3);
    assert!(q.sufficient);
    assert_eq!(q.median, P_44700);
    let report = client.check(&100);
    assert!(report.ok);
    assert_eq!(report.quorum_count, 3);
}

#[test]
fn chainlink_stale_beyond_own_bound_excluded() {
    let env = Env::default();
    let mut feeds = Vec::new(&env);
    feeds.push_back(sep40_feed(&env, P_44700 - 50 * DOLLAR, NOW - 60, 14));
    feeds.push_back(sep40_feed(&env, P_44700 + 50 * DOLLAR, NOW - 60, 14));
    // 25h old > 24h bound: excluded even though price agrees.
    feeds.push_back(chainlink_feed(&env, P_44700, NOW - 90_000, 86_400));
    let client = deploy(&env, feeds, 7_200, 3, 2);
    let q = client.quote();
    assert_eq!(q.fresh_count, 2);
    assert!(!q.sufficient);
    assert!(!client.check(&100).ok);
}

#[test]
fn chainlink_outlier_trimmed_by_quorum() {
    let env = Env::default();
    let mut feeds = Vec::new(&env);
    feeds.push_back(sep40_feed(&env, P_44700 - 50 * DOLLAR, NOW - 60, 14));
    feeds.push_back(sep40_feed(&env, P_44700 + 50 * DOLLAR, NOW - 60, 14));
    feeds.push_back(chainlink_feed(&env, P_44700 * 2, NOW - 3_600, 86_400));
    let client = deploy(&env, feeds, 7_200, 2, 2);
    let report = client.check(&100);
    assert!(report.ok);
    assert_eq!(report.filtered_count, 1);
    assert_eq!(report.median, P_44700);
}
