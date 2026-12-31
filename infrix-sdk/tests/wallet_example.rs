//! The contract of infrix-core's docs/quickstart.md, in its own file because a module holds one contract.

// #region wallet
use infrix_sdk::prelude::*;

#[contract]
pub struct Wallet {
    owner: Address,
}

#[contract_impl]
impl Wallet {
    #[init]
    pub fn new() -> Self {
        Self { owner: env::caller() }
    }

    /// The balance of a token account on the network.
    #[view]
    pub fn check_balance(&self, account: Address) -> U256 {
        l0::get_balance(&account)
    }

    /// Sends tokens as the identity whose signature was verified for this call.
    #[call]
    pub fn transfer(&mut self, from: Address, to: Address, amount: U256) -> Result<bool, Error> {
        env::require(env::caller() == self.owner, Error::Unauthorized)?;
        l0::transfer(&from, &to, &amount)?;
        Ok(true)
    }
}
// #endregion

#[test]
fn the_wallet_publishes_its_functions() {
    let schema = Wallet::__schema_json();
    assert!(schema.contains("check_balance") && schema.contains("transfer"), "{schema}");
}
