//! The examples of infrix-core's docs/rust-api.md. Each region is one example of the page, which is rendered from this file: what the
//! page shows is what the compiler accepted. `cargo test` compiles it.
#![allow(dead_code, unused_variables)]

use infrix_sdk::prelude::*;

fn u256(bytes: &[u8; 32]) -> Result<(), Error> {
    // #region u256
    let a = U256::from_u64(1000);
    let b = U256::from_u128(1_000_000_000_000_000_000);
    let c = U256::from_be_bytes(bytes);

    let sum = a.checked_add(&b).ok_or(Error::Overflow)?; // None on overflow
    let quotient = b.checked_div(&a).ok_or(Error::DivisionByZero)?;
    let enough: bool = b >= a;

    let bytes: [u8; 32] = sum.to_be_bytes();
    // #endregion
    Ok(())
}

fn hash(data: &[u8]) {
    // #region hash
    let digest: Hash = crypto::sha256(data);
    let bytes: &[u8; 32] = digest.as_bytes();
    let same: bool = digest == Hash::from_bytes(*bytes);
    // #endregion
}

fn address() -> Result<(), Error> {
    // #region address
    let token = Address::from_str("acc://alice.acme/tokens").ok_or(Error::InvalidArgument)?;
    let identity: Option<&str> = token.adi();
    let is_identity: bool = token.is_adi();
    let missing: bool = Address::empty().is_empty();
    // #endregion
    Ok(())
}

fn topic(digest: Hash) {
    // #region topic
    let signature = Topic::from_u32(tokens::acu20::TRANSFER_EVENT);
    let indexed = Topic::from_hash(digest);
    // #endregion
}

fn storage_direct(owner: &Address) -> Result<(), Error> {
    // #region storage
    storage::set(b"note", b"hello");
    storage::set_encoded(b"owner", owner)?;

    let note: Option<Vec<u8>> = storage::get(b"note"); // None when never set
    let owner: Option<Address> = storage::get_decoded(b"owner");

    let known: bool = storage::has(b"note");
    let size: Option<usize> = storage::size(b"note");
    storage::delete(b"note");
    // #endregion
    Ok(())
}

fn storage_map(owner: &Address, amount: &U256) -> Result<(), Error> {
    // #region storage-map
    let balances = storage::StorageMap::new(b"balances_");
    balances.set_encoded(owner.as_bytes(), amount)?;
    let balance: U256 = balances.get_decoded(owner.as_bytes()).unwrap_or(U256::ZERO);
    // #endregion
    Ok(())
}

fn storage_value() -> Result<(), Error> {
    // #region storage-value
    let supply: storage::StorageValue<U256> = storage::StorageValue::new(b"supply");
    supply.set(&U256::from_u64(1000))?;
    let current: U256 = supply.get().unwrap_or(U256::ZERO);
    // #endregion
    Ok(())
}

fn environment() -> Result<(), Error> {
    // #region env
    let caller: Address = env::caller(); // who called this contract: an identity, or another contract
    let origin: Address = env::origin(); // who started the whole chain of calls
    let this: Address = env::self_address();

    let height: u64 = env::block_height();
    let last: Option<Hash> = env::block_hash(height - 1); // one of the 256 blocks before this one, or None
    let left: u64 = env::gas_remaining();

    env::require(!caller.is_empty(), Error::Unauthorized)?; // answers the error: return it
    env::assert(left > 1000, "too little gas left"); // fails the call with that message
    env::log_at(env::LogLevel::Warn, "running low"); // read in the contract's log, also when the call fails
    // #endregion
    Ok(())
}

fn accounts(tokens: &Address, data: &Address, page: &Address, to: &Address) -> Result<(), Error> {
    // #region l0
    let balance: U256 = l0::get_balance(tokens);
    if let Some(account) = l0::get_account(data) {
        let entries: u64 = account.data_entry_count;
    }
    let delegates: Vec<Address> = l0::get_delegates(page)?;

    // carried out as the contract's own child intents, after this call has succeeded
    l0::queue_data(data, &[b"entry"], "", false)?;
    let intent: String = l0::mint(tokens, to, &U256::from_u64(5))?; // the child intent's id
    // #endregion
    Ok(())
}

// #region event
#[event]
pub struct Transfer {
    #[indexed]
    pub from: Address,
    #[indexed]
    pub to: Address,
    pub amount: U256,
}

fn announce(from: Address, to: Address, amount: U256) -> Result<(), Error> {
    Transfer { from, to, amount }.emit()
}
// #endregion

fn manual_event(from: &Address, data: &[u8]) {
    // #region emit
    let signature = Topic::from_u32(tokens::acu20::TRANSFER_EVENT);
    let sender = Topic::from_bytes(crypto::hash_address(from));
    events::emit(&[signature, sender], data); // at most four topics
    // #endregion
}

fn cryptography(
    data: &[u8],
    signature: &[u8; 64],
    public_key: &[u8; 32],
    digest: &[u8; 32],
    proof: &[u8],
    operator_key: &[u8; 33],
) {
    // #region crypto
    let hash: Hash = crypto::keccak256(data);
    let joined: Hash = crypto::sha256_multi(&[data, signature]); // the parts one after another, no copy

    let valid: bool = crypto::ed25519_verify(data, signature, public_key);
    // the uncompressed key that signed a 32-byte digest; None when no key did
    let signer: Option<[u8; 65]> = crypto::secp256k1_recover(digest, signature, 0);
    let claim: Option<crypto::PlasmaClaim> = crypto::plasma_verify(proof, operator_key);
    // #endregion
}

fn disclosure(request_json: &[u8]) -> Result<(), Error> {
    // #region disclosure
    // the holder proves an issuer signed a document, and shows only the messages it chooses
    let shown: crypto::Disclosure = crypto::disclosed_messages(request_json)?;
    let country: &[u8; 32] = shown.message(2).ok_or(Error::InvalidInput)?; // None when the holder kept it back
    let kept_back: u32 = shown.hidden;
    // #endregion
    Ok(())
}

fn cross_contract(token: &Address, owner: &Address) -> Result<(), Error> {
    // #region calls
    let mut args = [0u8; 256];
    let written = owner.encode(&mut args)?;
    let mut input = [0u8; 260];
    let length = infrix_sdk::calls::build_call(
        infrix_sdk::utils::selector("balance_of"),
        &args[..written],
        &mut input,
    );
    let answer: Vec<u8> = infrix_sdk::calls::call(token, &input[..length])?;
    let balance = U256::decode(&answer)?;
    // #endregion
    Ok(())
}

fn governed(params: &[u8], credential: &str) -> Result<(), Error> {
    // #region governance
    let intent: String = governance::submit_intent("CONTRACT_CALL", params)?;
    let verdict: Vec<u8> = governance::verify_credential(credential, "kyc")?;
    governance::require_approval("treasurer", 2)?;
    // #endregion
    Ok(())
}

fn governed_objects(holder: &str) -> Result<(), Error> {
    // #region objects
    let fields = br#"{"holder":"acc://alice.acme","claims":{"degree":"PhD"}}"#;
    let create: String = governance::create_object("credential", fields)?; // the child intent's id, not the object's
    let state: String = governance::get_intent_status(&create)?;

    let credential: Vec<u8> = governance::get_object("credential", "cred-001")?; // JSON
    let revoke: String = governance::transition_object("credential", "cred-001", "revoked")?;
    // #endregion
    Ok(())
}

fn governed_checks() -> Result<(), Error> {
    // #region checks
    if !governance::has_capability("acc://alice.acme", "token:transfer") {
        return Err(Error::CapabilityDenied);
    }
    if !governance::has_role("acc://alice.acme", "admin") {
        return Err(Error::RoleRequired);
    }
    let grant: String = governance::grant_capability(
        "acc://bob.acme",
        &["token:transfer"],
        "acc://dex.acme/exchange", // the contract the grant is for
        "*",                       // any workflow stage
        "operational",
    )?;
    // #endregion
    Ok(())
}

fn governed_answers(intent_id: &str) -> Result<(), Error> {
    // #region answers
    governance::require_approval("treasurer", 2)?; // the call goes no further until two have approved
    let decision: Vec<u8> = governance::evaluate_policy("token_transfer")?; // JSON, for this contract's own scope
    let evidence: Vec<u8> = governance::get_evidence(intent_id)?; // JSON
    // #endregion
    Ok(())
}

fn authority(account: &Address) -> Result<(), Error> {
    // #region authority
    let authorized: bool = l0::check_authority(account, &env::caller());
    env::require(authorized, Error::Unauthorized)?;
    // #endregion
    Ok(())
}

// #region require-role
#[require_role("admin")]
fn set_limit(limit: U256) -> Result<(), Error> {
    storage::set_encoded(b"limit", &limit) // reached only when the caller holds the role
}
// #endregion

// #region require-capability
#[require_capability("token:transfer")]
fn send(to: Address, amount: U256) -> Result<(), Error> {
    l0::transfer(&env::self_address(), &to, &amount)
}
// #endregion

// #region require-approval
#[require_approval(threshold = 2)]
fn withdraw(to: Address, amount: U256) -> Result<(), Error> {
    l0::transfer(&env::self_address(), &to, &amount)
}

#[require_approval(threshold = 3, role = "board_member")]
fn dissolve() -> Result<(), Error> {
    storage::set(b"dissolved", b"1");
    Ok(())
}
// #endregion

// #region governed
#[governed]
fn settle() -> Result<(), Error> {
    storage::set(b"settled", b"1"); // runs when the submitted intent is executed
    Ok(())
}
// #endregion

// #region evidenced
#[evidenced]
fn close_books() -> Result<(), Error> {
    storage::set(b"closed", b"1");
    Ok(())
}
// #endregion

// #region stacked
#[require_role("admin")]
#[require_capability("token:transfer")]
#[require_approval(threshold = 2, role = "board_member")]
#[evidenced]
fn critical_transfer(to: Address, amount: U256) -> Result<(), Error> {
    l0::transfer(&env::self_address(), &to, &amount)
}
// #endregion

fn math(a: &U256, b: &U256) -> Result<(), Error> {
    // #region math
    use infrix_sdk::utils::safe_math;

    let sum: U256 = safe_math::add(a, b)?; // Error::Overflow
    let rest: U256 = safe_math::sub(a, b)?; // Error::Underflow
    let share: U256 = safe_math::div(a, b)?; // Error::DivisionByZero
    // #endregion
    Ok(())
}

// #region reentrancy
static GUARD: infrix_sdk::utils::ReentrancyGuard = infrix_sdk::utils::ReentrancyGuard::new(b"__lock");

fn pay_out(to: &Address, input: &[u8]) -> Result<Vec<u8>, Error> {
    let _lock = GUARD.enter()?; // Error::ReentrancyDetected when it is already inside
    infrix_sdk::calls::call(to, input)
} // released here
// #endregion

fn components(new_owner: &Address) -> Result<(), Error> {
    // #region components
    let ownable = access::Ownable::standard();
    ownable.only_owner()?; // Error::Unauthorized for anyone else
    ownable.transfer_ownership(new_owner)?;

    security::Pausable::standard().when_not_paused()?;
    // #endregion
    Ok(())
}

// #region encode
pub struct Order {
    pub id: u64,
    pub amount: U256,
}

impl Encode for Order {
    fn encode(&self, buffer: &mut [u8]) -> Result<usize, Error> {
        let id = self.id.encode(buffer)?;
        Ok(id + self.amount.encode(&mut buffer[id..])?)
    }
}

impl Decode for Order {
    fn decode(data: &[u8]) -> Result<Self, Error> {
        let (id, used) = u64::decode_with_len(data)?;
        Ok(Order { id, amount: U256::decode(&data[used..])? })
    }
}
// #endregion

// #region contract
#[contract]
pub struct Counter {
    owner: Address,
    count: u64,
}

#[contract_impl]
impl Counter {
    /// Runs once, at deployment, and takes no arguments.
    #[init]
    pub fn new() -> Self {
        Self { owner: env::caller(), count: 0 }
    }

    /// Changes the contract's state.
    #[call]
    pub fn add(&mut self, amount: u64) -> Result<u64, Error> {
        env::require(env::caller() == self.owner, Error::Unauthorized)?;
        self.count = self.count.checked_add(amount).ok_or(Error::Overflow)?;
        Ok(self.count)
    }

    /// Only reads.
    #[view]
    pub fn count(&self) -> u64 {
        self.count
    }
}
// #endregion

#[test]
fn an_order_survives_its_own_encoding() {
    let mut buffer = [0u8; 64];
    let order = Order { id: 7, amount: U256::from_u64(300) };
    let written = order.encode(&mut buffer).unwrap();
    let back = Order::decode(&buffer[..written]).unwrap();
    assert!(written == 40 && back.id == 7 && back.amount == order.amount);
}
