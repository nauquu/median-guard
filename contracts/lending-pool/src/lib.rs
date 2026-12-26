//! LendingPool — minimal liquidation consumer gated by MedianGuard.
//! Liquidation first calls guard(bps); divergence/staleness blocks it
//! on-chain with PriceUntrusted instead of liquidating at a bad price.
#![no_std]
use soroban_sdk::{contract, contractclient, contracterror, contractevent, contractimpl, contracttype, Address, Env};

#[contractclient(name = "MedianGuardClient")]
pub trait MedianGuardInterface {
    fn guard(env: Env, max_deviation_bps: u32) -> Result<i128, soroban_sdk::Error>;
}

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum Error {
    InvalidAmount = 1,
    NoPosition = 2,
    PriceUntrusted = 3,
    Healthy = 4,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Position {
    pub collateral: i128, // token stroops (7dp)
    pub debt_usd: i128,   // USD, 7dp
    pub liquidated: bool,
}

#[contractevent]
pub struct Liquidated {
    #[topic]
    pub user: Address,
    pub price: i128,
    pub collateral: i128,
    pub debt_usd: i128,
}

#[contracttype]
#[derive(Clone)]
enum DataKey { Admin, Guard, ThresholdBps, Position(Address) }

#[contract]
pub struct LendingPool;

#[contractimpl]
impl LendingPool {
    pub fn __constructor(env: Env, admin: Address, guard: Address, threshold_bps: u32) {
        let s = env.storage().instance();
        s.set(&DataKey::Admin, &admin);
        s.set(&DataKey::Guard, &guard);
        s.set(&DataKey::ThresholdBps, &threshold_bps);
    }
    pub fn guard(env: Env) -> Address { env.storage().instance().get(&DataKey::Guard).unwrap() }
    pub fn open_position(env: Env, user: Address, collateral: i128, debt_usd: i128) -> Result<(), Error> {
        user.require_auth();
        if collateral <= 0 || debt_usd <= 0 { return Err(Error::InvalidAmount); }
        env.storage().persistent().set(&DataKey::Position(user), &Position { collateral, debt_usd, liquidated: false });
        Ok(())
    }
    pub fn position(env: Env, user: Address) -> Option<Position> {
        env.storage().persistent().get(&DataKey::Position(user))
    }
    /// Liquidate if debt > 80% of collateral value at guarded price (14dp).
    pub fn liquidate(env: Env, user: Address) -> Result<i128, Error> {
        let key = DataKey::Position(user.clone());
        let mut pos: Position = env.storage().persistent().get(&key).ok_or(Error::NoPosition)?;
        if pos.liquidated { return Err(Error::NoPosition); }
        let s = env.storage().instance();
        let guard_addr: Address = s.get(&DataKey::Guard).unwrap();
        let threshold: u32 = s.get(&DataKey::ThresholdBps).unwrap();
        let price = MedianGuardClient::new(&env, &guard_addr).try_guard(&threshold)
            .map_err(|_| Error::PriceUntrusted)?.map_err(|_| Error::PriceUntrusted)?;
        // collateral value USD 7dp = collateral(7dp)*price(14dp)/1e14
        let value = pos.collateral.checked_mul(price).ok_or(Error::InvalidAmount)? / 100_000_000_000_000i128;
        if pos.debt_usd * 100 <= value * 80 { return Err(Error::Healthy); }
        pos.liquidated = true;
        env.storage().persistent().set(&key, &pos);
        Liquidated { user, price, collateral: pos.collateral, debt_usd: pos.debt_usd }.publish(&env);
        Ok(price)
    }
}
#[cfg(test)]
mod test;
