//! MockOracle — an admin-controlled SEP-40 oracle for fault injection.
//!
//! Deployed on testnet next to MedianGuard so anyone can break a feed on
//! purpose (flash-spike the price, freeze the timestamp) and watch the
//! guard trim the outlier or block consumers on-chain. Testnet only: the
//! admin key is a throwaway demo account, published in the demo UI.

#![no_std]

use soroban_sdk::{
    contract, contracterror, contractevent, contractimpl, contracttype, vec, Address, Env, Symbol,
    Vec,
};

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Asset {
    Stellar(Address),
    Other(Symbol),
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PriceData {
    pub price: i128,
    pub timestamp: u64,
}

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum Error {
    InvalidPrice = 1,
}

#[contractevent]
pub struct PriceSet {
    pub price: i128,
    pub timestamp: u64,
}

#[contracttype]
#[derive(Clone)]
enum DataKey {
    Admin,
    Asset,
    Decimals,
    Price,
    Timestamp,
}

#[contract]
pub struct MockOracle;

#[contractimpl]
impl MockOracle {
    pub fn __constructor(env: Env, admin: Address, asset: Symbol, decimals: u32) {
        let s = env.storage().instance();
        s.set(&DataKey::Admin, &admin);
        s.set(&DataKey::Asset, &asset);
        s.set(&DataKey::Decimals, &decimals);
        s.set(&DataKey::Price, &0i128);
        s.set(&DataKey::Timestamp, &0u64);
    }

    /// Set the price (scaled by this oracle's decimals) and its timestamp.
    /// Admin only. Pass an old timestamp to simulate a frozen feed.
    pub fn set_price(env: Env, price: i128, timestamp: u64) -> Result<(), Error> {
        let admin: Address = env.storage().instance().get(&DataKey::Admin).unwrap();
        admin.require_auth();
        if price <= 0 {
            return Err(Error::InvalidPrice);
        }
        let s = env.storage().instance();
        s.set(&DataKey::Price, &price);
        s.set(&DataKey::Timestamp, &timestamp);
        PriceSet { price, timestamp }.publish(&env);
        Ok(())
    }

    pub fn admin(env: Env) -> Address {
        env.storage().instance().get(&DataKey::Admin).unwrap()
    }

    // -- SEP-40 -------------------------------------------------------------

    pub fn lastprice(env: Env, asset: Asset) -> Option<PriceData> {
        let s = env.storage().instance();
        let mine: Symbol = s.get(&DataKey::Asset).unwrap();
        if asset != Asset::Other(mine) {
            return None;
        }
        let price: i128 = s.get(&DataKey::Price).unwrap_or(0);
        if price <= 0 {
            return None;
        }
        Some(PriceData {
            price,
            timestamp: s.get(&DataKey::Timestamp).unwrap_or(0),
        })
    }

    pub fn decimals(env: Env) -> u32 {
        env.storage().instance().get(&DataKey::Decimals).unwrap()
    }

    pub fn resolution(_env: Env) -> u32 {
        1
    }

    pub fn base(env: Env) -> Asset {
        Asset::Other(Symbol::new(&env, "USD"))
    }

    pub fn assets(env: Env) -> Vec<Asset> {
        let mine: Symbol = env.storage().instance().get(&DataKey::Asset).unwrap();
        vec![&env, Asset::Other(mine)]
    }
}
