extern crate std;
use super::*;
use median_guard::{Asset as GuardAsset, Feed, MedianGuard, Sep40Feed};
use mock_oracle::{MockOracle, MockOracleClient};
use soroban_sdk::testutils::{Address as _, Ledger as _};
use soroban_sdk::{symbol_short, Env, Vec};
const NOW: u64 = 1_800_000_000;
const PRICE: i128 = 11_750_000_000_000; // $0.1175 14dp
fn setup() -> (Env, LendingPoolClient<'static>, std::vec::Vec<MockOracleClient<'static>>, Address) {
    let env = Env::default(); env.mock_all_auths(); env.ledger().set_timestamp(NOW);
    let admin = Address::generate(&env); let user = Address::generate(&env);
    let mut feeds = Vec::new(&env); let mut mocks = std::vec::Vec::new();
    for _ in 0..3 {
        let id = env.register(MockOracle, (admin.clone(), symbol_short!("XLM"), 14u32));
        let m = MockOracleClient::new(&env, &id); m.set_price(&PRICE, &(NOW-30)); mocks.push(m);
        feeds.push_back(Feed::Sep40(Sep40Feed{oracle:id, asset:GuardAsset::Other(symbol_short!("XLM"))}));
    }
    let guard = env.register(MedianGuard, (admin.clone(), symbol_short!("XLM"), feeds, 3600u64, 2u32, 2u32));
    let pool = env.register(LendingPool, (admin, guard, 100u32));
    let client = LendingPoolClient::new(&env,&pool);
    (env, client, mocks, user)
}
#[test] fn liquidates_unhealthy_at_guarded_price() {
    let (_e,pool,_m,user)=setup();
    pool.open_position(&user,&(1000*10_000_000),&(100*10_000_000));
    assert_eq!(pool.liquidate(&user), PRICE);
    assert!(pool.position(&user).unwrap().liquidated);
}
#[test] fn divergence_blocks_liquidation() {
    let (_e,pool,mocks,user)=setup();
    pool.open_position(&user,&(1000*10_000_000),&(100*10_000_000));
    mocks[0].set_price(&(PRICE*150/100),&NOW); mocks[1].set_price(&(PRICE*50/100),&NOW);
    assert_eq!(pool.try_liquidate(&user), Err(Ok(Error::PriceUntrusted)));
    assert!(!pool.position(&user).unwrap().liquidated);
}
#[test] fn healthy_position_not_liquidated() {
    let (_e,pool,_m,user)=setup();
    pool.open_position(&user,&(1000*10_000_000),&(50*10_000_000));
    assert_eq!(pool.try_liquidate(&user), Err(Ok(Error::Healthy)));
}
