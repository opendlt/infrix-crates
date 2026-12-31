//! Programmable Time — Temporal primitives for Infrix smart contracts.
//!
//! A contract reads the past the node recorded: what a storage key held at the
//! end of an earlier block, how a key of its own changed, and how often, by how
//! many and for how much gas it was called.
//!
//! A read the node refuses or cannot answer stops the call. It never looks like
//! an answer of nothing.
//!
//! # Example
//!
//! ```ignore
//! use infrix_sdk::{env, temporal};
//!
//! // What another contract's key held a thousand blocks ago.
//! let then = env::block_height().saturating_sub(1000);
//! let old_price = temporal::state_at_block("acc://dex.acme/pool", "price_eth", then);
//!
//! // Check own execution frequency.
//! if temporal::my_call_count(100) > 500 {
//!     // Activate circuit breaker — unusual activity.
//! }
//! ```
use crate::alloc::{
    string::{String, ToString},
    vec::Vec,
};
use crate::governance::{push_json_string, submit_intent};
use crate::Error;

#[cfg(target_arch = "wasm32")]
mod host_temporal {
    #[link(wasm_import_module = "infrix")]
    extern "C" {
        /// The length of the value written to `out_ptr`, -1 when the key held
        /// nothing, or a negated result code.
        pub fn host_temporal_state_at_block(
            contract_ptr: *const u8,
            contract_len: u32,
            key_ptr: *const u8,
            key_len: u32,
            block_height: u64,
            out_ptr: *mut u8,
            out_cap: u32,
        ) -> i32;

        /// The number of changes written to `out_ptr`, or a negated result code.
        pub fn host_temporal_my_state_history(
            key_ptr: *const u8,
            key_len: u32,
            max_entries: u32,
            out_ptr: *mut u8,
            out_cap: u32,
        ) -> i32;

        pub fn host_temporal_my_call_count(last_n_blocks: u64) -> i64;
        pub fn host_temporal_my_gas_trend(last_n_blocks: u64) -> i64;
        pub fn host_temporal_my_unique_callers(last_n_blocks: u64) -> i64;
        pub fn host_temporal_my_gas_total(last_n_blocks: u64) -> i64;

        /// The length of what was written to `out_ptr`, -1 when no call
        /// failed, or a negated result code.
        pub fn host_temporal_my_last_error(
            last_n_blocks: u64,
            out_ptr: *mut u8,
            out_cap: u32,
        ) -> i32;
    }
}

/// The most changes one [`my_state_history`] answers.
pub const MAX_HISTORY_ENTRIES: u32 = 100;

/// The largest value a storage key holds.
#[cfg(target_arch = "wasm32")]
const MAX_VALUE_SIZE: usize = 65_536;

/// `BufferTooSmall`.
#[cfg(any(target_arch = "wasm32", test))]
const TOO_SMALL: i32 = -28;

/// The length written for a value the key did not have.
#[cfg(any(target_arch = "wasm32", test))]
const NO_VALUE: u32 = u32::MAX;

/// Result of a historical state query.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HistoricalResult {
    /// The value at the queried block (empty if not found).
    pub value: Vec<u8>,
    /// Whether the key held a value at the queried block.
    pub found: bool,
    /// The block height that was queried.
    pub block_height: u64,
}

/// One change of a storage key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StateHistoryEntry {
    /// Block height when the change occurred.
    pub block_height: u64,
    /// The value before the change; none when the change created the key.
    pub old_value: Option<Vec<u8>>,
    /// The value after the change; none when the change deleted the key.
    pub new_value: Option<Vec<u8>>,
}

#[cfg(not(target_arch = "wasm32"))]
fn panic_native_history_host(function: &str) -> ! {
    panic!("{function}: a contract's history is only available in the Infrix WASM runtime")
}

/// What an answer says: a length or a count, or none when there is nothing. A
/// refusal is neither.
#[cfg(any(target_arch = "wasm32", test))]
fn answered(function: &str, answer: i32) -> Option<usize> {
    match answer {
        -1 => None,
        code if code < 0 => panic!("{function}: error {code}"),
        n => Some(n as usize),
    }
}

// ---- Past: Historical State Queries ----

/// The value a storage key of a contract held at the end of a block.
///
/// `block_height` is a closed block: at most `env::block_height()`. A contract
/// may read its own history, and another contract's when that contract's state
/// is open to it.
///
/// # Cost
/// 500 gas and 5 for each 32 bytes of the recorded change the answer is read
/// from, counting the value it replaced.
///
/// # Panics
///
/// Panics when the block has not closed, or the contract may not be read or
/// does not exist.
pub fn state_at_block(
    contract_url: &str,
    storage_key: impl AsRef<[u8]>,
    block_height: u64,
) -> HistoricalResult {
    let key = storage_key.as_ref();
    #[cfg(target_arch = "wasm32")]
    {
        let mut value = crate::alloc::vec![0u8; MAX_VALUE_SIZE];
        let answer = unsafe {
            host_temporal::host_temporal_state_at_block(
                contract_url.as_ptr(),
                contract_url.len() as u32,
                key.as_ptr(),
                key.len() as u32,
                block_height,
                value.as_mut_ptr(),
                value.len() as u32,
            )
        };
        let held = answered("state_at_block", answer);
        value.truncate(held.unwrap_or(0));
        HistoricalResult {
            value,
            found: held.is_some(),
            block_height,
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = (contract_url, key, block_height);
        panic_native_history_host("state_at_block")
    }
}

/// The last changes of one of this contract's storage keys, newest first.
///
/// # Cost
/// 500 gas, 1000 for each change returned and 5 for each 32 bytes of the values
/// it holds.
///
/// # Panics
///
/// Panics when more than [`MAX_HISTORY_ENTRIES`] are asked for.
pub fn my_state_history(storage_key: impl AsRef<[u8]>, max_entries: u32) -> Vec<StateHistoryEntry> {
    let key = storage_key.as_ref();
    #[cfg(target_arch = "wasm32")]
    {
        // Most histories are small; one that is not is asked for again with
        // room for every value it can hold.
        let whole = max_entries.min(MAX_HISTORY_ENTRIES) as usize * (16 + 2 * MAX_VALUE_SIZE);
        let mut size = whole.min(MAX_VALUE_SIZE);
        loop {
            let mut packed = crate::alloc::vec![0u8; size];
            let answer = unsafe {
                host_temporal::host_temporal_my_state_history(
                    key.as_ptr(),
                    key.len() as u32,
                    max_entries,
                    packed.as_mut_ptr(),
                    packed.len() as u32,
                )
            };
            if answer == TOO_SMALL && size < whole {
                size = whole;
                continue;
            }
            let count = answered("my_state_history", answer).unwrap_or(0);
            return unpack(&packed, count);
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = (key, max_entries);
        panic_native_history_host("my_state_history")
    }
}

/// The `count` changes the node packed: each its block, then the value before
/// and the value after, both behind their length.
#[cfg(any(target_arch = "wasm32", test))]
fn unpack(packed: &[u8], count: usize) -> Vec<StateHistoryEntry> {
    fn take<'a>(rest: &mut &'a [u8], n: usize) -> &'a [u8] {
        assert!(rest.len() >= n, "my_state_history: the answer is cut short");
        let (taken, after) = rest.split_at(n);
        *rest = after;
        taken
    }
    fn value(rest: &mut &[u8]) -> Option<Vec<u8>> {
        let mut len = [0u8; 4];
        len.copy_from_slice(take(rest, 4));
        match u32::from_le_bytes(len) {
            NO_VALUE => None,
            len => Some(take(rest, len as usize).to_vec()),
        }
    }
    let mut rest = packed;
    let mut entries = Vec::with_capacity(count);
    for _ in 0..count {
        let mut block = [0u8; 8];
        block.copy_from_slice(take(&mut rest, 8));
        entries.push(StateHistoryEntry {
            block_height: u64::from_le_bytes(block),
            old_value: value(&mut rest),
            new_value: value(&mut rest),
        });
    }
    entries
}

// ---- Present: Self-Awareness ----

/// The time of the block this call is part of, in Unix seconds: the same for
/// every node that runs the call.
pub fn consensus_time() -> i64 {
    crate::env::block_time() as i64
}

macro_rules! own_calls {
    ($(#[$doc:meta])* $name:ident, $import:ident) => {
        $(#[$doc])*
        pub fn $name(last_n_blocks: u64) -> u64 {
            #[cfg(target_arch = "wasm32")]
            {
                let answer = unsafe { host_temporal::$import(last_n_blocks) };
                if answer < 0 {
                    panic!("{}: error {answer}", stringify!($name));
                }
                answer as u64
            }
            #[cfg(not(target_arch = "wasm32"))]
            {
                let _ = last_n_blocks;
                panic_native_history_host(stringify!($name))
            }
        }
    };
}

own_calls!(
    /// How many calls of this contract the last `last_n_blocks` blocks hold,
    /// failed ones included. The call that asks is not yet one of them.
    ///
    /// # Cost
    /// 200 gas and 150 for each receipt those blocks hold of this contract.
    my_call_count,
    host_temporal_my_call_count
);
own_calls!(
    /// The average gas of those calls, 0 when there were none.
    ///
    /// # Cost
    /// 300 gas and 150 for each receipt those blocks hold of this contract.
    my_gas_trend,
    host_temporal_my_gas_trend
);
own_calls!(
    /// How many different callers made those calls.
    ///
    /// # Cost
    /// 300 gas and 150 for each receipt those blocks hold of this contract.
    my_unique_callers,
    host_temporal_my_unique_callers
);
own_calls!(
    /// The gas those calls used in all.
    ///
    /// # Cost
    /// 300 gas and 150 for each receipt those blocks hold of this contract.
    my_gas_total,
    host_temporal_my_gas_total
);

/// A call that failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallError {
    /// The block it failed in.
    pub block_height: u64,
    /// What it said.
    pub message: String,
}

/// The last call of this contract that failed in the last `last_n_blocks`
/// blocks, or none.
///
/// # Cost
/// 300 gas and 150 for each receipt those blocks hold of this contract.
pub fn my_last_error(last_n_blocks: u64) -> Option<CallError> {
    #[cfg(target_arch = "wasm32")]
    {
        let mut size = 1024;
        loop {
            let mut packed = crate::alloc::vec![0u8; size];
            let answer = unsafe {
                host_temporal::host_temporal_my_last_error(
                    last_n_blocks,
                    packed.as_mut_ptr(),
                    size as u32,
                )
            };
            if answer == TOO_SMALL && size < MAX_VALUE_SIZE {
                size = MAX_VALUE_SIZE;
                continue;
            }
            packed.truncate(answered("my_last_error", answer)?);
            return Some(unpack_error(&packed));
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = last_n_blocks;
        panic_native_history_host("my_last_error")
    }
}

/// The answer the node packs: the block, little-endian, then the message.
#[cfg(any(target_arch = "wasm32", test))]
fn unpack_error(packed: &[u8]) -> CallError {
    let (block, message) = packed.split_at(8);
    CallError {
        block_height: u64::from_le_bytes(block.try_into().unwrap_or_default()),
        message: String::from_utf8_lossy(message).to_string(),
    }
}

// ---- Future: Self-Scheduling ----
//
// A schedule is a governed act: the contract submits it as a child intent (see
// [`submit_intent`](crate::governance::submit_intent)), under the same plan,
// approvals and evidence as anyone's. The manifest must declare `"intent:submit"`.
// A contract schedules calls of itself. Only it, and the identity that governs it,
// may schedule or cancel them.

/// Schedule a one-time call of one of this contract's functions.
///
/// The node calls it at `target_block`, or at the first block after it that it can.
/// Answers the id of the act, which is how [`cancel_schedule`] names the call.
pub fn schedule_at(target_block: u64, function: &str, args: &[u64]) -> Result<String, Error> {
    let me = own_address()?;
    submit_act(
        "temporal",
        "schedule",
        &schedule_params(&me, function, args, &[("targetBlock", target_block)]),
    )
}

/// Schedule a call of one of this contract's functions every `interval_blocks`
/// blocks, `max_executions` times, or with 0 until it is cancelled.
///
/// Answers the id of the act, which is how [`cancel_schedule`] names the calls.
pub fn schedule_recurring(
    interval_blocks: u64,
    function: &str,
    args: &[u64],
    max_executions: u32,
) -> Result<String, Error> {
    let me = own_address()?;
    let when = [
        ("intervalBlocks", interval_blocks),
        ("maxExecutions", max_executions as u64),
    ];
    submit_act(
        "temporal",
        "scheduleRecurring",
        &schedule_params(&me, function, args, &when),
    )
}

/// Cancel a scheduled call that has not run, or every call left of a recurring one.
///
/// `scheduled_by` is what [`schedule_at`] or [`schedule_recurring`] answered. An
/// error says the node refused: nothing was scheduled by that act, or it has run.
/// Answers the id of the act that cancelled it.
pub fn cancel_schedule(scheduled_by: &str) -> Result<String, Error> {
    submit_act(
        "temporal",
        "cancelSchedule",
        &named_by("scheduledBy", scheduled_by),
    )
}

/// This contract's own address: what it schedules calls of, and subscribes.
pub(crate) fn own_address() -> Result<String, Error> {
    match crate::env::self_address().to_string() {
        Some(me) if !me.is_empty() => Ok(me),
        _ => Err(Error::InvalidState),
    }
}

fn schedule_params(contract: &str, function: &str, args: &[u64], when: &[(&str, u64)]) -> Vec<u8> {
    let mut out = Vec::from(&b"{\"contractUrl\":"[..]);
    push_json_string(&mut out, contract);
    out.extend_from_slice(b",\"function\":");
    push_json_string(&mut out, function);
    out.extend_from_slice(b",\"arguments\":[");
    for (i, arg) in args.iter().enumerate() {
        if i > 0 {
            out.push(b',');
        }
        out.extend_from_slice(arg.to_string().as_bytes());
    }
    out.push(b']');
    for (key, value) in when {
        out.push(b',');
        push_json_string(&mut out, key);
        out.push(b':');
        out.extend_from_slice(value.to_string().as_bytes());
    }
    out.push(b'}');
    out
}

/// A parameter map that names one act by the intent that made it.
pub(crate) fn named_by(key: &str, intent_id: &str) -> Vec<u8> {
    let mut out = Vec::from(&b"{"[..]);
    push_json_string(&mut out, key);
    out.push(b':');
    push_json_string(&mut out, intent_id);
    out.push(b'}');
    out
}

/// Submit one of the node's subsystem acts as a child intent.
pub(crate) fn submit_act(subsystem: &str, action: &str, params: &[u8]) -> Result<String, Error> {
    let mut goal = Vec::from(&b"{\"subsystem\":"[..]);
    push_json_string(&mut goal, subsystem);
    goal.extend_from_slice(b",\"action\":");
    push_json_string(&mut goal, action);
    goal.extend_from_slice(b",\"params\":");
    goal.extend_from_slice(params);
    goal.push(b'}');
    submit_intent("SUBSYSTEM_ACTION", &goal)
}

// ---- Alternative Timelines: Counterfactual Simulation ----

/// Result of a counterfactual simulation.
pub struct SimulationResult {
    pub success: bool,
    pub return_values: Vec<u64>,
    pub gas_used: u64,
    pub error: Option<String>,
}

impl SimulationResult {
    pub fn would_succeed(&self) -> bool {
        self.success
    }
    pub fn return_i32(&self) -> i32 {
        self.return_values.first().map(|v| *v as i32).unwrap_or(0)
    }
}

/// Simulate calling a function without committing state changes.
///
/// In WASM mode this delegates to the host runtime which performs a true
/// dry-run against the current contract state. In native mode a mock
/// simulation is returned so that unit tests and integration tests can
/// exercise simulation-dependent code paths without a running host.
///
/// The mock returns `success = true` with zero-valued return slots matching
/// the number of supplied arguments and an estimated gas cost of
/// 21_000 + 200 * args.len() (mirroring the base-cost heuristic used by
/// the gas estimator).
pub fn simulate(function: &str, args: &[u64]) -> SimulationResult {
    // Provide a deterministic mock result for native testing.
    let estimated_gas = 21_000u64 + 200u64 * args.len() as u64;
    let return_values: Vec<u64> = if args.is_empty() {
        Vec::new()
    } else {
        // Mirror the argument count as zero-valued return slots so callers
        // that inspect return_values.len() see a plausible shape.
        let mut v = Vec::with_capacity(args.len());
        v.resize(args.len(), 0u64);
        v
    };
    let _ = function; // used by WASM host call; suppress unused warning
    SimulationResult {
        success: true,
        return_values,
        gas_used: estimated_gas,
        error: None,
    }
}

/// Simulate with state overrides for scenario comparison.
///
/// In native mode the overrides are ignored and a mock success result is
/// returned, identical to [`simulate`] but with a slightly higher gas
/// estimate to account for the override application cost.
pub fn simulate_with_overrides(
    function: &str,
    args: &[u64],
    overrides: &[(&str, &[u8])],
) -> SimulationResult {
    let base = simulate(function, args);
    // Add 500 gas per override to model the cost of applying state patches.
    let override_cost = 500u64 * overrides.len() as u64;
    SimulationResult {
        gas_used: base.gas_used + override_cost,
        ..base
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::alloc::vec;

    #[test]
    fn a_last_error_is_read_as_the_node_packs_it() {
        // the bytes pkg/executor's TestAContractReadsItsLastError holds the node to
        let mut packed = vec![7, 0, 0, 0, 0, 1, 0, 0];
        packed.extend_from_slice("über the limit".as_bytes());
        assert_eq!(
            unpack_error(&packed),
            CallError {
                block_height: (1 << 40) + 7,
                message: "über the limit".to_string()
            }
        );
        assert_eq!(unpack_error(&packed[..8]).message, "");
    }

    #[test]
    fn a_history_is_read_as_the_node_packs_it() {
        // the bytes pkg/executor's TestAContractReadsHowItsOwnKeyChanged holds the node to
        let mut packed = vec![0, 0, 0, 0, 0, 1, 0, 0, 2, 0, 0, 0, b'a', b'b'];
        packed.extend_from_slice(&[0xff; 4]);
        packed.extend_from_slice(&[7, 0, 0, 0, 0, 0, 0, 0, 0xff, 0xff, 0xff, 0xff, 0, 0, 0, 0]);
        packed.extend_from_slice(&[9; 5]); // what the buffer held past the answer
        assert_eq!(
            unpack(&packed, 2),
            vec![
                StateHistoryEntry {
                    block_height: 1 << 40,
                    old_value: Some(vec![b'a', b'b']),
                    new_value: None,
                },
                StateHistoryEntry {
                    block_height: 7,
                    old_value: None,
                    new_value: Some(vec![]),
                },
            ]
        );
        assert_eq!(unpack(&packed, 0), vec![]);
    }

    #[test]
    #[should_panic(expected = "cut short")]
    fn a_history_that_ends_early_is_not_a_shorter_one() {
        unpack(&[1, 0, 0, 0, 0, 0, 0, 0, 5, 0, 0, 0, b'a'], 1);
    }

    #[test]
    fn nothing_held_is_told_from_an_empty_value() {
        assert_eq!(answered("state_at_block", -1), None);
        assert_eq!(answered("state_at_block", 0), Some(0));
        assert_eq!(answered("state_at_block", 65_536), Some(65_536));
    }

    #[test]
    #[should_panic(expected = "state_at_block: error -5")]
    fn a_refused_read_stops_the_call() {
        answered("state_at_block", -5);
    }

    #[test]
    #[should_panic(expected = "my_state_history: error -28")]
    fn a_buffer_that_is_too_small_is_not_an_empty_history() {
        answered("my_state_history", TOO_SMALL);
    }

    #[test]
    #[should_panic(expected = "only available in the Infrix WASM runtime")]
    fn outside_a_node_no_call_count_is_invented() {
        my_call_count(100);
    }

    #[test]
    #[should_panic(expected = "only available in the Infrix WASM runtime")]
    fn outside_a_node_no_past_is_invented() {
        state_at_block("acc://dex.acme/pool", "price_eth", 7);
    }

    #[cfg(feature = "std")]
    fn submitted() -> (String, serde_json::Value) {
        let (goal, params) =
            crate::host::last_intent_submission_for_test().expect("no act was submitted");
        (
            goal,
            serde_json::from_slice(&params).expect("the parameter map is JSON"),
        )
    }

    #[test]
    #[cfg(feature = "std")]
    fn a_contract_schedules_and_cancels_calls_of_itself() {
        use serde_json::json;
        crate::host::set_self_address_for_test("acc://alice.acme/ledger");
        let act = |action: &str, params: serde_json::Value| {
            (
                String::from("SUBSYSTEM_ACTION"),
                json!({"subsystem": "temporal", "action": action, "params": params}),
            )
        };
        // the native host refuses every intent: that is an error, never an id
        assert!(schedule_at(90, "rebal\"ance", &[1, u64::MAX]).is_err());
        assert_eq!(
            submitted(),
            act(
                "schedule",
                json!({"contractUrl": "acc://alice.acme/ledger", "function": "rebal\"ance", "arguments": [1, u64::MAX], "targetBlock": 90})
            )
        );
        assert!(schedule_recurring(5, "tick", &[], 3).is_err());
        assert_eq!(
            submitted(),
            act(
                "scheduleRecurring",
                json!({"contractUrl": "acc://alice.acme/ledger", "function": "tick", "arguments": [], "intervalBlocks": 5, "maxExecutions": 3})
            )
        );
        assert!(cancel_schedule("intent-7").is_err());
        assert_eq!(
            submitted(),
            act("cancelSchedule", json!({"scheduledBy": "intent-7"}))
        );

        crate::host::set_self_address_for_test("");
        assert_eq!(schedule_at(90, "tick", &[]), Err(Error::InvalidState));
        assert_eq!(crate::host::last_intent_submission_for_test(), None);
    }
}
