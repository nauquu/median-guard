extern crate std;

use super::*;
use std::boxed::Box;
use median_guard::{Asset as GuardAsset, Feed, MedianGuard, Sep40Feed};
use soroban_sdk::testutils::{Address as _, Ledger as _};
use soroban_sdk::{contract, contractimpl, symbol_short, Env, Map, Vec};

const NOW: u64 = 1_800_000_000;
const DOLLAR: i128 = 100_000_000_000_000; // $1 at 14 decimals
const BTC_PRICE: i128 = 49_000 * DOLLAR;
const ETH_PRICE: i128 = 1_577 * DOLLAR;

#[contract]
pub struct MockSep40;

#[contractimpl]
impl MockSep40 {
    pub fn set(env: Env, price: i128, timestamp: u64) {
        let s = env.storage().instance();
        s.set(&symbol_short!("price"), &price);
        s.set(&symbol_short!("ts"), &timestamp);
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
    pub fn decimals(_env: Env) -> u32 {
        14
    }
}

/// Minimal lending consumer: liquidates when debt exceeds 80% of the
/// guarded collateral value. It knows only the router address — swapping
/// a single-feed oracle for MedianGuardRouter needs no consumer change.
#[contract]
pub struct LendingPool;

#[contractclient(name = "RouterClient2")]
pub trait RouterIface {
    fn guard(env: Env, asset: Symbol, max_deviation_bps: u32) -> Result<i128, soroban_sdk::Error>;
}

#[contractimpl]
impl LendingPool {
    /// Returns true when the position is liquidatable at the guarded price.
    /// Propagates the guard error (liquidation blocked) when the price
    /// cannot be trusted.
    pub fn liquidatable(
        env: Env,
        router: Address,
        asset: Symbol,
        collateral_units: i128,
        debt_usd_14dp: i128,
    ) -> Result<bool, soroban_sdk::Error> {
        let price = match RouterClient2::new(&env, &router).try_guard(&asset, &100) { Ok(Ok(p)) => p, Ok(Err(e)) => return Err(e), Err(_) => return Err(soroban_sdk::Error::from_contract_error(3)) };
        let value = collateral_units * price; // units are whole coins
        Ok(debt_usd_14dp * 100 > value * 80)
    }
}

struct Fixture {
    env: Env,
    router: MedianGuardRouterClient<'static>,
    router_id: Address,
    btc_mocks: std::vec::Vec<MockSep40Client<'static>>,
    eth_mocks: std::vec::Vec<MockSep40Client<'static>>,
    admin: Address,
}

fn guard_for(
    env: &Env,
    admin: &Address,
    asset: Symbol,
    price: i128,
) -> (Address, std::vec::Vec<MockSep40Client<'static>>) {
    let mut feeds = Vec::new(env);
    let mut mocks = std::vec::Vec::new();
    for delta in [-10 * DOLLAR, 0, 10 * DOLLAR] {
        // Leak the env clone so mock clients can be 'static in the fixture.
        let id = env.register(MockSep40, ());
        let mock = MockSep40Client::new(env, &id);
        mock.set(&(price + delta), &(NOW - 60));
        mocks.push(MockSep40Client::new(
            Box::leak(Box::new(env.clone())),
            &id,
        ));
        feeds.push_back(Feed::Sep40(Sep40Feed {
            oracle: id,
            asset: GuardAsset::Other(asset.clone()),
        }));
    }
    let guard_id = env.register(
        MedianGuard,
        (admin.clone(), asset, feeds, 7200u64, 2u32, 2u32),
    );
    (guard_id, mocks)
}

fn setup() -> Fixture {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().set_timestamp(NOW);
    let admin = Address::generate(&env);
    let (btc_guard, btc_mocks) = guard_for(&env, &admin, symbol_short!("BTC"), BTC_PRICE);
    let (eth_guard, eth_mocks) = guard_for(&env, &admin, symbol_short!("ETH"), ETH_PRICE);
    let mut routes = Map::new(&env);
    routes.set(symbol_short!("BTC"), btc_guard);
    routes.set(symbol_short!("ETH"), eth_guard);
    let router_id = env.register(MedianGuardRouter, (admin.clone(), routes));
    let router = MedianGuardRouterClient::new(Box::leak(Box::new(env.clone())), &router_id);
    Fixture {
        env,
        router,
        router_id,
        btc_mocks,
        eth_mocks,
        admin,
    }
}

#[test]
fn sep40_multi_asset() {
    let f = setup();
    let assets = f.router.assets();
    assert_eq!(assets.len(), 2);
    assert_eq!(f.router.decimals(), 14);
    assert_eq!(f.router.base(), Asset::Other(symbol_short!("USD")));
    let btc = f
        .router
        .lastprice(&Asset::Other(symbol_short!("BTC")))
        .unwrap();
    assert_eq!(btc.price, BTC_PRICE);
    let eth = f
        .router
        .lastprice(&Asset::Other(symbol_short!("ETH")))
        .unwrap();
    assert_eq!(eth.price, ETH_PRICE);
    assert!(f
        .router
        .lastprice(&Asset::Other(symbol_short!("DOGE")))
        .is_none());
}

#[test]
fn guard_and_check_per_asset() {
    let f = setup();
    assert_eq!(f.router.guard(&symbol_short!("BTC"), &100), BTC_PRICE);
    assert_eq!(f.router.guard(&symbol_short!("ETH"), &100), ETH_PRICE);
    let report = f.router.check(&symbol_short!("ETH"), &100);
    assert!(report.ok);
    assert_eq!(report.quorum_count, 3);
    assert_eq!(
        f.router.try_guard(&symbol_short!("DOGE"), &100),
        Err(Ok(Error::UnknownAsset))
    );
}

#[test]
fn lending_single_feed_spike_does_not_liquidate() {
    let f = setup();
    let pool_id = f.env.register(LendingPool, ());
    let pool = LendingPoolClient::new(&f.env, &pool_id);
    // 1 BTC collateral, $30k debt: healthy at $49k (61% LTV).
    let debt = 30_000 * DOLLAR;
    assert!(!pool.liquidatable(&f.router_id, &symbol_short!("BTC"), &1, &debt));
    // One feed crashes -50% (manipulated): quorum trims it, no liquidation.
    f.btc_mocks[0].set(&(BTC_PRICE / 2), &(NOW - 30));
    assert!(!pool.liquidatable(&f.router_id, &symbol_short!("BTC"), &1, &debt));
    let report = f.router.check(&symbol_short!("BTC"), &100);
    assert!(report.ok);
    assert_eq!(report.filtered_count, 1);
}

#[test]
fn lending_consensus_crash_allows_liquidation() {
    let f = setup();
    let pool_id = f.env.register(LendingPool, ());
    let pool = LendingPoolClient::new(&f.env, &pool_id);
    let debt = 30_000 * DOLLAR;
    // All ETH feeds agree ETH crashed to $1,000: 20 ETH = $20k < debt/0.8.
    for mock in &f.eth_mocks {
        mock.set(&(1_000 * DOLLAR), &(NOW - 30));
    }
    assert!(pool.liquidatable(&f.router_id, &symbol_short!("ETH"), &20, &debt));
}

#[test]
fn lending_divergence_blocks_liquidation() {
    let f = setup();
    let pool_id = f.env.register(LendingPool, ());
    let pool = LendingPoolClient::new(&f.env, &pool_id);
    // Feeds split three ways: no quorum within 100 bps.
    f.btc_mocks[0].set(&(40_000 * DOLLAR), &(NOW - 30));
    f.btc_mocks[1].set(&(49_000 * DOLLAR), &(NOW - 30));
    f.btc_mocks[2].set(&(60_000 * DOLLAR), &(NOW - 30));
    assert!(pool
        .try_liquidatable(&f.router_id, &symbol_short!("BTC"), &1, &(30_000 * DOLLAR))
        .is_err());
    let report = f.router.check(&symbol_short!("BTC"), &100);
    assert!(!report.ok);
    assert_eq!(report.reason, 1);
}

#[test]
fn set_route_replaces_guard() {
    let f = setup();
    let (new_eth, _mocks) = guard_for(&f.env, &f.admin, symbol_short!("ETH"), 2_000 * DOLLAR);
    f.router.set_route(&symbol_short!("ETH"), &new_eth);
    assert_eq!(f.router.guard(&symbol_short!("ETH"), &100), 2_000 * DOLLAR);
    // BTC route untouched.
    assert_eq!(f.router.guard(&symbol_short!("BTC"), &100), BTC_PRICE);
}
