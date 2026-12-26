extern crate std;

use super::*;
use median_guard::{Asset as GuardAsset, Feed, MedianGuard, MedianGuardClient as GuardClient, Sep40Feed};
use mock_oracle::{MockOracle, MockOracleClient};
use soroban_sdk::testutils::{Address as _, Ledger as _};
use soroban_sdk::{symbol_short, token, Env, Vec};

const NOW: u64 = 1_800_000_000;
/// XLM at $0.1175, 14 decimals.
const XLM_PRICE: i128 = 11_750_000_000_000;
const XLM: i128 = 10_000_000; // 1 XLM in stroops

struct Fixture<'a> {
    env: Env,
    vault: SafeVaultClient<'a>,
    mocks: std::vec::Vec<MockOracleClient<'a>>,
    user: Address,
    token_addr: Address,
}

fn setup() -> Fixture<'static> {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().set_timestamp(NOW);
    let admin = Address::generate(&env);
    let user = Address::generate(&env);

    // Three mock SEP-40 oracles quoting XLM/USD, all fresh and agreeing.
    let mut feeds = Vec::new(&env);
    let mut mocks = std::vec::Vec::new();
    for _ in 0..3 {
        let id = env.register(MockOracle, (admin.clone(), symbol_short!("XLM"), 14u32));
        let mock = MockOracleClient::new(&env, &id);
        mock.set_price(&XLM_PRICE, &(NOW - 30));
        mocks.push(mock);
        feeds.push_back(Feed::Sep40(Sep40Feed {
            oracle: id,
            asset: GuardAsset::Other(symbol_short!("XLM")),
        }));
    }

    let guard_id = env.register(
        MedianGuard,
        (admin.clone(), symbol_short!("XLM"), feeds, 3600u64, 2u32, 2u32),
    );
    // Sanity: the guard vouches for the price before the vault exists.
    assert_eq!(
        GuardClient::new(&env, &guard_id).guard(&100),
        XLM_PRICE
    );

    let token_contract = env.register_stellar_asset_contract_v2(admin.clone());
    let token_addr = token_contract.address();
    token::StellarAssetClient::new(&env, &token_addr).mint(&user, &(1_000 * XLM));

    let vault_id = env.register(
        SafeVault,
        (admin.clone(), guard_id, token_addr.clone(), 100u32),
    );

    Fixture {
        vault: SafeVaultClient::new(&env, &vault_id),
        env,
        mocks,
        user,
        token_addr,
    }
}

#[test]
fn deposit_and_withdraw_happy_path() {
    let f = setup();
    f.vault.deposit(&f.user, &(100 * XLM));
    assert_eq!(f.vault.balance_of(&f.user), 100 * XLM);

    let price = f.vault.withdraw(&f.user, &(40 * XLM));
    assert_eq!(price, XLM_PRICE);
    assert_eq!(f.vault.balance_of(&f.user), 60 * XLM);
    assert_eq!(
        token::TokenClient::new(&f.env, &f.token_addr).balance(&f.user),
        940 * XLM
    );
}

#[test]
fn single_spiking_feed_is_trimmed_withdrawal_still_works() {
    let f = setup();
    f.vault.deposit(&f.user, &(100 * XLM));
    // One oracle flash-spikes +50%. Quorum of the other two still agrees,
    // so the vault keeps operating at the honest price.
    f.mocks
        .get(0)
        .unwrap()
        .set_price(&(XLM_PRICE * 150 / 100), &(NOW - 5));
    let price = f.vault.withdraw(&f.user, &(10 * XLM));
    assert_eq!(price, XLM_PRICE);
}

#[test]
fn divergence_blocks_withdrawal() {
    let f = setup();
    f.vault.deposit(&f.user, &(100 * XLM));
    // Two feeds break in opposite directions: no agreeing quorum remains.
    f.mocks
        .get(0)
        .unwrap()
        .set_price(&(XLM_PRICE * 150 / 100), &(NOW - 5));
    f.mocks
        .get(1)
        .unwrap()
        .set_price(&(XLM_PRICE * 50 / 100), &(NOW - 5));
    assert_eq!(
        f.vault.try_withdraw(&f.user, &(10 * XLM)),
        Err(Ok(Error::PriceUntrusted))
    );
    // Funds did not move.
    assert_eq!(f.vault.balance_of(&f.user), 100 * XLM);
}

#[test]
fn stale_feeds_block_withdrawal() {
    let f = setup();
    f.vault.deposit(&f.user, &(100 * XLM));
    // Freeze two feeds two hours in the past (max age is one hour).
    f.mocks.get(0).unwrap().set_price(&XLM_PRICE, &(NOW - 7200));
    f.mocks.get(1).unwrap().set_price(&XLM_PRICE, &(NOW - 7200));
    assert_eq!(
        f.vault.try_withdraw(&f.user, &(10 * XLM)),
        Err(Ok(Error::PriceUntrusted))
    );
    assert_eq!(f.vault.balance_of(&f.user), 100 * XLM);
}

#[test]
fn collateral_value_uses_guarded_median() {
    let f = setup();
    f.vault.deposit(&f.user, &(100 * XLM));
    // 100 XLM * $0.1175 = $11.75, scaled by 10^7.
    assert_eq!(f.vault.collateral_value_usd(&f.user), 117_500_000);
}

#[test]
fn cannot_withdraw_more_than_balance() {
    let f = setup();
    f.vault.deposit(&f.user, &(10 * XLM));
    assert_eq!(
        f.vault.try_withdraw(&f.user, &(11 * XLM)),
        Err(Ok(Error::InsufficientBalance))
    );
}

#[test]
fn zero_and_negative_amounts_rejected() {
    let f = setup();
    assert_eq!(
        f.vault.try_deposit(&f.user, &0),
        Err(Ok(Error::InvalidAmount))
    );
    assert_eq!(
        f.vault.try_deposit(&f.user, &(-5 * XLM)),
        Err(Ok(Error::InvalidAmount))
    );
    f.vault.deposit(&f.user, &(10 * XLM));
    assert_eq!(
        f.vault.try_withdraw(&f.user, &0),
        Err(Ok(Error::InvalidAmount))
    );
    assert_eq!(
        f.vault.try_withdraw(&f.user, &(-1 * XLM)),
        Err(Ok(Error::InvalidAmount))
    );
    // Nothing moved in either direction.
    assert_eq!(f.vault.balance_of(&f.user), 10 * XLM);
    assert_eq!(
        token::TokenClient::new(&f.env, &f.token_addr).balance(&f.user),
        990 * XLM
    );
}

#[test]
fn withdraw_exact_full_balance_then_empty() {
    let f = setup();
    f.vault.deposit(&f.user, &(25 * XLM));
    // Withdrawing the exact balance is allowed (boundary, not overdraw).
    let price = f.vault.withdraw(&f.user, &(25 * XLM));
    assert_eq!(price, XLM_PRICE);
    assert_eq!(f.vault.balance_of(&f.user), 0);
    assert_eq!(f.vault.collateral_value_usd(&f.user), 0);
    assert_eq!(
        f.vault.try_withdraw(&f.user, &(1 * XLM)),
        Err(Ok(Error::InsufficientBalance))
    );
}

#[test]
fn deposit_allowed_while_price_untrusted_collateral_uses_median_tier() {
    let f = setup();
    // Break two feeds in opposite directions before any deposit: no
    // agreeing quorum remains, so withdrawals must block.
    f.mocks
        .get(0)
        .unwrap()
        .set_price(&(XLM_PRICE * 150 / 100), &(NOW - 5));
    f.mocks
        .get(1)
        .unwrap()
        .set_price(&(XLM_PRICE * 50 / 100), &(NOW - 5));

    // Deposits are never price-gated: adding collateral is always safe.
    f.vault.deposit(&f.user, &(100 * XLM));
    assert_eq!(f.vault.balance_of(&f.user), 100 * XLM);
    assert_eq!(
        f.vault.try_withdraw(&f.user, &(10 * XLM)),
        Err(Ok(Error::PriceUntrusted))
    );
    // collateral_value_usd deliberately uses the median tier (freshness +
    // min_feeds only, no deviation budget): the median of
    // 1.5P / 0.5P / P is P, so the valuation still reports $11.75 even
    // while the guard tier blocks withdrawals. Consumers must not treat
    // this number as guard-vouched.
    assert_eq!(f.vault.collateral_value_usd(&f.user), 117_500_000);
}
