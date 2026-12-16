//! SafeVault — a minimal collateral vault that refuses to move funds when
//! the price cannot be trusted.
//!
//! Users deposit a token (native XLM in the demo) and withdraw it later.
//! Every withdrawal first calls `MedianGuard::guard(threshold_bps)`: if the
//! oracle feeds diverge, go stale, or drop below quorum, the guard's typed
//! error propagates and the withdrawal transaction fails on-chain — the
//! exact behavior a lending pool needs when a feed flash-spikes, instead of
//! liquidating (or being drained) at a manipulated price.

#![no_std]

use soroban_sdk::{
    contract, contractclient, contracterror, contractevent, contractimpl, contracttype, token,
    Address, Env,
};

/// The slice of MedianGuard SafeVault depends on.
#[contractclient(name = "MedianGuardClient")]
pub trait MedianGuardInterface {
    fn guard(env: Env, max_deviation_bps: u32) -> Result<i128, soroban_sdk::Error>;
    fn median_price(env: Env) -> Result<i128, soroban_sdk::Error>;
}

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum Error {
    InsufficientBalance = 1,
    InvalidAmount = 2,
    /// MedianGuard refused to vouch for the price (divergence / stale /
    /// not enough feeds). The guard's own error code is in the event log
    /// of the failed invocation's simulation.
    PriceUntrusted = 3,
}

#[contractevent]
pub struct Deposited {
    #[topic]
    pub from: Address,
    pub amount: i128,
}

#[contractevent]
pub struct Withdrawn {
    #[topic]
    pub to: Address,
    pub amount: i128,
    /// Guarded price (14 decimals) at withdrawal time.
    pub price: i128,
}

#[contracttype]
#[derive(Clone)]
enum DataKey {
    Admin,
    Guard,
    Token,
    ThresholdBps,
    Balance(Address),
}

#[contract]
pub struct SafeVault;

#[contractimpl]
impl SafeVault {
    pub fn __constructor(
        env: Env,
        admin: Address,
        guard: Address,
        token: Address,
        threshold_bps: u32,
    ) {
        let s = env.storage().instance();
        s.set(&DataKey::Admin, &admin);
        s.set(&DataKey::Guard, &guard);
        s.set(&DataKey::Token, &token);
        s.set(&DataKey::ThresholdBps, &threshold_bps);
    }

    /// Deposit collateral. Deposits are always allowed — adding collateral
    /// is safe even when the price feed is broken.
    pub fn deposit(env: Env, from: Address, amount: i128) -> Result<(), Error> {
        from.require_auth();
        if amount <= 0 {
            return Err(Error::InvalidAmount);
        }
        let token_addr: Address = env.storage().instance().get(&DataKey::Token).unwrap();
        token::TokenClient::new(&env, &token_addr)
            .transfer(&from, &env.current_contract_address(), &amount);
        let key = DataKey::Balance(from.clone());
        let bal: i128 = env.storage().persistent().get(&key).unwrap_or(0);
        env.storage().persistent().set(&key, &(bal + amount));
        Deposited { from, amount }.publish(&env);
        Ok(())
    }

    /// Withdraw collateral — but only while MedianGuard vouches for the
    /// price within the configured deviation budget. When feeds diverge or
    /// go stale this fails with `PriceUntrusted` and no funds move.
    pub fn withdraw(env: Env, to: Address, amount: i128) -> Result<i128, Error> {
        to.require_auth();
        if amount <= 0 {
            return Err(Error::InvalidAmount);
        }
        let key = DataKey::Balance(to.clone());
        let bal: i128 = env.storage().persistent().get(&key).unwrap_or(0);
        if bal < amount {
            return Err(Error::InsufficientBalance);
        }

        let s = env.storage().instance();
        let guard_addr: Address = s.get(&DataKey::Guard).unwrap();
        let threshold_bps: u32 = s.get(&DataKey::ThresholdBps).unwrap();
        let price = MedianGuardClient::new(&env, &guard_addr)
            .try_guard(&threshold_bps)
            .map_err(|_| Error::PriceUntrusted)?
            .map_err(|_| Error::PriceUntrusted)?;

        env.storage().persistent().set(&key, &(bal - amount));
        let token_addr: Address = s.get(&DataKey::Token).unwrap();
        token::TokenClient::new(&env, &token_addr)
            .transfer(&env.current_contract_address(), &to, &amount);
        Withdrawn {
            to,
            amount,
            price,
        }
        .publish(&env);
        Ok(price)
    }

    pub fn balance_of(env: Env, who: Address) -> i128 {
        env.storage()
            .persistent()
            .get(&DataKey::Balance(who))
            .unwrap_or(0)
    }

    /// USD value of a user's collateral at the guarded median price,
    /// scaled by 10^7 (matching native XLM's 7 decimals). Fails when the
    /// guard cannot produce a trustworthy median.
    pub fn collateral_value_usd(env: Env, who: Address) -> Result<i128, Error> {
        let guard_addr: Address = env.storage().instance().get(&DataKey::Guard).unwrap();
        let price = MedianGuardClient::new(&env, &guard_addr)
            .try_median_price()
            .map_err(|_| Error::PriceUntrusted)?
            .map_err(|_| Error::PriceUntrusted)?;
        let bal = Self::balance_of(env, who);
        // bal is token units (10^7 per XLM); price is USD * 10^14.
        // value_usd * 10^7 = bal * price / 10^14.
        Ok(bal.saturating_mul(price) / 100_000_000_000_000)
    }

    // -- admin --------------------------------------------------------------

    pub fn set_threshold(env: Env, threshold_bps: u32) {
        Self::require_admin(&env);
        env.storage()
            .instance()
            .set(&DataKey::ThresholdBps, &threshold_bps);
    }

    pub fn set_guard(env: Env, guard: Address) {
        Self::require_admin(&env);
        env.storage().instance().set(&DataKey::Guard, &guard);
    }

    pub fn config(env: Env) -> (Address, Address, Address, u32) {
        let s = env.storage().instance();
        (
            s.get(&DataKey::Admin).unwrap(),
            s.get(&DataKey::Guard).unwrap(),
            s.get(&DataKey::Token).unwrap(),
            s.get(&DataKey::ThresholdBps).unwrap(),
        )
    }
}

impl SafeVault {
    fn require_admin(env: &Env) {
        let admin: Address = env.storage().instance().get(&DataKey::Admin).unwrap();
        admin.require_auth();
    }
}

#[cfg(test)]
mod test;
