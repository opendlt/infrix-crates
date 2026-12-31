//! Sentient Contracts — Native awareness primitives for Infrix smart contracts.
//!
//! What a contract reads of its surroundings while it runs: the node's data
//! feeds, how it has been called, what left it, and whether another contract is
//! quarantined; and how it has the node call it later.
//!
//! # Example
//!
//! ```ignore
//! use infrix_sdk::sentient;
//!
//! let (price, confidence, _) = sentient::price("BTC/USD")?;
//! if confidence >= 90 && price > 50_000_00 {
//!     // Bitcoin is above $50,000, and the feed is confident of it.
//! }
//! ```
use crate::alloc::{string::String, vec::Vec};
use crate::governance::push_json_string;
use crate::temporal::{named_by, own_address, submit_act};
use crate::Error;

#[cfg(target_arch = "wasm32")]
mod host_sentient {
    #[link(wasm_import_module = "infrix")]
    extern "C" {
        /// The length of the reading written to `out_ptr`, -1 for a feed the node
        /// does not hold, or a negated result code.
        pub fn host_sentient_feed(
            name_ptr: *const u8,
            name_len: u32,
            out_ptr: *mut u8,
            out_cap: u32,
        ) -> i32;
        pub fn host_sentient_my_value_outflow(last_n_blocks: u64) -> i64;
        /// 1, 0, or a negated result code.
        pub fn host_sentient_is_quarantined(contract_ptr: *const u8, contract_len: u32) -> i32;
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn panic_native_surroundings_host(function: &str) -> ! {
    panic!("{function}: a contract's surroundings are only available in the Infrix WASM runtime")
}

// ---- Data Feeds ----

/// What a data feed says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Feed {
    /// The value, in [`unit`](Feed::unit). A price is in cents.
    pub value: i64,
    /// How confident the feed is of it, in millionths: 1,000,000 is certain.
    pub confidence: u32,
    /// The block the value was last set in.
    pub updated_at: u64,
    /// What the value counts, such as `cents` or `seconds`.
    pub unit: String,
    /// Where the value comes from, as the feed's record states it.
    pub source: String,
}

/// Read a data feed of the node.
///
/// A feed answers only while it is fresh: each has a bound, in blocks, on the age
/// of its last governed update.
///
/// # Errors
///
/// `Error::AccountNotFound` for a feed the node does not hold,
/// `Error::InvalidState` for one that is not fresh, and `Error::Unauthorized` for
/// one the node does not trust.
///
/// # Cost
/// 100 gas.
pub fn feed(name: &str) -> Result<Feed, Error> {
    #[cfg(target_arch = "wasm32")]
    {
        // a feed's name, unit and source are short: this is room for any the node keeps
        let mut packed = crate::alloc::vec![0u8; 1024];
        let answer = unsafe {
            host_sentient::host_sentient_feed(
                name.as_ptr(),
                name.len() as u32,
                packed.as_mut_ptr(),
                packed.len() as u32,
            )
        };
        match answer {
            -1 => Err(Error::AccountNotFound),
            code if code < 0 => Err(Error::from_code(code.unsigned_abs())),
            length => Ok(unpack_feed(&packed[..length as usize])),
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = name;
        panic_native_surroundings_host("feed")
    }
}

/// The answer the node packs: the value, the confidence and the block, then the
/// unit and the source, each after its length; all little-endian.
#[cfg(any(target_arch = "wasm32", test))]
fn unpack_feed(packed: &[u8]) -> Feed {
    fn take<const N: usize>(rest: &mut &[u8]) -> [u8; N] {
        let (head, tail) = rest.split_at(N);
        *rest = tail;
        head.try_into().unwrap_or([0; N])
    }
    fn text(rest: &mut &[u8]) -> String {
        let length = u32::from_le_bytes(take(rest)) as usize;
        let (head, tail) = rest.split_at(length);
        *rest = tail;
        String::from_utf8_lossy(head).into_owned()
    }
    let mut rest = packed;
    Feed {
        value: i64::from_le_bytes(take(&mut rest)),
        confidence: u32::from_le_bytes(take(&mut rest)),
        updated_at: u64::from_le_bytes(take(&mut rest)),
        unit: text(&mut rest),
        source: text(&mut rest),
    }
}

/// The price of a trading pair such as `BTC/USD`: in cents, with the feed's
/// confidence in whole percent and the block it was last set in.
///
/// # Errors
///
/// As [`feed`]: a price that is not fresh is an error, never an old price.
///
/// # Cost
/// 100 gas.
pub fn price(pair: &str) -> Result<(i64, u32, u64), Error> {
    let feed = feed(pair)?;
    Ok((feed.value, feed.confidence / 10_000, feed.updated_at))
}

/// The time of the block this call is part of, in Unix seconds: the same for
/// every node that runs the call.
pub use crate::temporal::consensus_time as timestamp;

pub use crate::env::random_seed;

// ---- Self-Scheduling ----

/// A contract schedules calls of itself: see [`temporal`](crate::temporal).
///
/// ```ignore
/// use infrix_sdk::{env, sentient};
///
/// // Check the pool ten blocks from now, and every hundred blocks until cancelled.
/// sentient::schedule(env::block_height() + 10, "liquidation_check", &[pool_id])?;
/// let heartbeat = sentient::schedule_recurring(100, "heartbeat", &[], 0)?;
/// sentient::cancel_schedule(&heartbeat)?;
/// ```
pub use crate::temporal::{cancel_schedule, schedule_at as schedule, schedule_recurring};

// ---- Cross-Contract Event Subscriptions ----

/// Have the node call `handler` on this contract for each event `source_contract`
/// emits under `event_name`. `"*"` for either means any.
///
/// The subscription is a governed act, submitted as a child intent; the manifest
/// must declare `"intent:submit"`. Answers the id of the act, which is how
/// [`remove_event_handler`] names the subscription.
///
/// ```ignore
/// use infrix_sdk::sentient;
///
/// let swaps = sentient::on_event("acc://dex.acme/pool", "ContractCalled:swap", "on_swap")?;
/// sentient::remove_event_handler(&swaps)?;
/// ```
pub fn on_event(source_contract: &str, event_name: &str, handler: &str) -> Result<String, Error> {
    let me = own_address()?;
    let mut params = Vec::new();
    for (key, value) in [
        ("subscriberContract", me.as_str()),
        ("sourceContract", source_contract),
        ("eventName", event_name),
        ("handlerFunction", handler),
    ] {
        params.push(if params.is_empty() { b'{' } else { b',' });
        push_json_string(&mut params, key);
        params.push(b':');
        push_json_string(&mut params, value);
    }
    params.push(b'}');
    submit_act("events", "subscribe", &params)
}

/// End a subscription. `subscribed_by` is what [`on_event`] answered. Answers the
/// id of the act that ended it.
pub fn remove_event_handler(subscribed_by: &str) -> Result<String, Error> {
    submit_act(
        "events",
        "unsubscribe",
        &named_by("subscribedBy", subscribed_by),
    )
}

// ---- Behavioral Self-Awareness ----

/// How this contract was called: how often, by how many, for how much gas, and
/// the last call that failed. See [`temporal`](crate::temporal).
///
/// ```ignore
/// use infrix_sdk::{env, sentient};
///
/// if sentient::my_call_count(100) > 500 {
///     env::log("circuit breaker activated: too many calls");
///     return;
/// }
/// if let Some(failed) = sentient::my_last_error(100) {
///     env::log(&failed.message);
/// }
/// ```
pub use crate::temporal::{
    my_call_count, my_gas_total, my_last_error, my_unique_callers, CallError,
};

/// The value that left this contract in the last `last_n_blocks` blocks: every
/// transfer the node made for it, the ones of this call included.
///
/// # Cost
/// 300 gas and 1 for each transfer in those blocks.
///
/// # Example
///
/// ```ignore
/// use infrix_sdk::{env, sentient};
///
/// if sentient::my_value_outflow(50) > MAX_OUTFLOW {
///     env::log("circuit breaker: outflow limit exceeded");
///     return;
/// }
/// ```
pub fn my_value_outflow(last_n_blocks: u64) -> u64 {
    #[cfg(target_arch = "wasm32")]
    {
        let answer = unsafe { host_sentient::host_sentient_my_value_outflow(last_n_blocks) };
        if answer < 0 {
            panic!("my_value_outflow: error {answer}");
        }
        answer as u64
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = last_n_blocks;
        panic_native_surroundings_host("my_value_outflow")
    }
}

// ---- Quarantine Awareness ----

/// Whether a contract is quarantined, so that this one can keep from calling it.
///
/// # Errors
///
/// `Error::Unauthorized` for a contract this one may not read about, or that does
/// not exist.
///
/// # Cost
/// 500 gas.
///
/// # Example
///
/// ```ignore
/// use infrix_sdk::{env, sentient};
///
/// if sentient::is_quarantined("acc://dex.acme/pool")? {
///     env::log("the pool is quarantined: no swap");
///     return Ok(());
/// }
/// ```
pub fn is_quarantined(contract_url: &str) -> Result<bool, Error> {
    #[cfg(target_arch = "wasm32")]
    {
        match unsafe {
            host_sentient::host_sentient_is_quarantined(
                contract_url.as_ptr(),
                contract_url.len() as u32,
            )
        } {
            code if code < 0 => Err(Error::from_code(code.unsigned_abs())),
            flagged => Ok(flagged != 0),
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = contract_url;
        panic_native_surroundings_host("is_quarantined")
    }
}

#[cfg(all(test, feature = "std"))]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    #[test]
    fn a_feed_is_read_as_the_node_packs_it() {
        // the bytes pkg/executor's TestAContractReadsAFeed holds the node to
        let packed = [
            0xfe, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x98, 0xe0, 0x0e, 0, 3, 0, 0, 0, 0, 1,
            0, 0, //
            5, 0, 0, 0, b'c', b'e', b'n', b't', b's', 8, 0, 0, 0, b'g', b'o', b'v', b'e', b'r',
            b'n', b'e', b'd',
        ];
        let want = Feed {
            value: -2,
            confidence: 975_000,
            updated_at: (1 << 40) + 3,
            unit: "cents".into(),
            source: "governed".into(),
        };
        assert_eq!(unpack_feed(&packed), want);
    }

    #[test]
    fn a_contract_subscribes_itself_and_names_the_subscription_by_its_act() {
        crate::host::set_self_address_for_test("acc://alice.acme/ledger");
        let submitted = || {
            let (goal, params) =
                crate::host::last_intent_submission_for_test().expect("no act was submitted");
            assert_eq!(goal, "SUBSYSTEM_ACTION");
            serde_json::from_slice::<Value>(&params).expect("the parameter map is JSON")
        };
        // the native host refuses every intent: that is an error, never an id
        assert!(on_event("acc://dex.acme/pool", "a \"swap\"", "on_swap").is_err());
        assert_eq!(
            submitted(),
            json!({"subsystem": "events", "action": "subscribe", "params": {
                "subscriberContract": "acc://alice.acme/ledger", "sourceContract": "acc://dex.acme/pool",
                "eventName": "a \"swap\"", "handlerFunction": "on_swap"}})
        );
        assert!(remove_event_handler("intent-9").is_err());
        assert_eq!(
            submitted(),
            json!({"subsystem": "events", "action": "unsubscribe", "params": {"subscribedBy": "intent-9"}})
        );
    }
}
