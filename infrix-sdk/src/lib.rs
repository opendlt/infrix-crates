//! Infrix Smart Contract SDK
//!
//! Policy-governed execution and evidence layer for Accumulate.

//!
//! This SDK provides all the tools needed to develop smart contracts for the Infrix platform.
//! Contracts execute as subordinate plugins within the governance pipeline:
//!   Intent -> Plan -> Approval -> **Execution** -> Outcome -> Evidence -> Anchor
//!
//! # Features
//!
//! - **Storage API**: Read/write contract state
//! - **L0 API**: Interact with Accumulate L0 (accounts, tokens, data)
//! - **Environment API**: Access execution context
//! - **Events API**: Emit indexed events
//! - **Crypto API**: Cryptographic operations
//! - **Contract Macros**: Procedural macros for contract development
//!
//! # Example
//!
//! ```ignore
//! use infrix_sdk::prelude::*;
//!
//! #[contract]
//! pub struct Counter {
//!     value: U256,
//! }
//!
//! #[contract_impl]
//! impl Counter {
//!     #[init]
//!     pub fn new() -> Self {
//!         Self { value: U256::ZERO }
//!     }
//!
//!     #[call]
//!     pub fn increment(&mut self) -> Result<(), Error> {
//!         self.value = self.value.checked_add(&U256::ONE)
//!             .ok_or(Error::Overflow)?;
//!         Ok(())
//!     }
//!
//!     #[view]
//!     pub fn get(&self) -> U256 {
//!         self.value
//!     }
//! }
//! ```

#![cfg_attr(not(feature = "std"), no_std)]

// Attribute macros refer to the public `infrix_sdk` path. Giving this crate
// that alias keeps those expansions valid when a contract is defined in the
// SDK's own test crate as well as in downstream contracts.
extern crate self as infrix_sdk;

#[cfg(feature = "alloc")]
extern crate alloc;

// When compiling for no_std + alloc (e.g. wasm32-unknown-unknown),
// bring core alloc types into scope so all modules can use Vec, String, format! etc.
#[cfg(feature = "alloc")]
#[allow(unused_imports)]
use alloc::{
    format,
    string::{String, ToString},
    vec,
    vec::Vec,
};

// Re-export infrix_types at crate root so proc macro generated code
// (which references `infrix_types::X`) can resolve through `use infrix_sdk::prelude::*`.
/// Has a panic tell the node why the contract stopped, and where. The contract macro calls it before
/// the contract runs; a contract built without `std` names its own handler (`env::report_panic`).
#[doc(hidden)]
pub fn report_panics() {
    #[cfg(all(target_arch = "wasm32", feature = "std"))]
    {
        use core::sync::atomic::{AtomicBool, Ordering};
        static SET: AtomicBool = AtomicBool::new(false);
        if SET.swap(true, Ordering::Relaxed) {
            return;
        }
        std::panic::set_hook(std::boxed::Box::new(|info| {
            let payload = info.payload();
            let said = payload
                .downcast_ref::<&str>()
                .copied()
                .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
                .unwrap_or("panicked");
            env::panicked(format_args!("{said}"), info.location())
        }));
    }
}

/// The dispatch ABI's guest allocator.
///
/// # Why a contract must export this
///
/// The host places a call's INPUT and OUTPUT buffers inside the contract's own
/// linear memory before invoking `__infrix_call`, and it must not choose the
/// address itself: a fixed offset collides with whatever the contract put
/// there. So the ABI requires two exports — `__alloc(size) -> ptr` and
/// `__free(ptr)` — and the host allocates through them.
///
/// The published SDK did not emit them. Measured 2026-09-05: a contract built
/// with `#[infrix::contract]` and dispatched by the platform failed at
/// `allocator export '__alloc' not found`, which means NO SDK-BUILT RUST
/// CONTRACT WAS DISPATCHABLE. It went unnoticed because the platform's own
/// conformance fixtures are hand-written WASM that export their own allocator.
///
/// `abi_alloc` stores the block's total size in an eight-byte header before the
/// pointer it returns, so `abi_free` can recover the layout — the host's `__free`
/// passes only a pointer. That is why this is a real allocator and not the
/// bump-and-leak the hand-written fixtures use.
///
/// Matrix row A.ABI.CODEC.DECLAREDTYPES.
#[doc(hidden)]
pub fn abi_alloc(size: i32) -> i32 {
    if size <= 0 {
        return 0;
    }
    let total = match (size as usize).checked_add(ABI_ALLOC_HEADER) {
        Some(t) => t,
        None => return 0,
    };
    let layout = match core::alloc::Layout::from_size_align(total, ABI_ALLOC_ALIGN) {
        Ok(l) => l,
        Err(_) => return 0,
    };
    // Safety: the layout is non-zero and correctly aligned.
    let base = unsafe { alloc::alloc::alloc(layout) };
    if base.is_null() {
        return 0;
    }
    // Safety: the header fits by construction and `base` is 8-byte aligned.
    unsafe { core::ptr::write(base as *mut u64, total as u64) };
    (base as usize + ABI_ALLOC_HEADER) as i32
}

/// Releases a block `abi_alloc` returned. A pointer this did not produce is
/// ignored rather than freed: the header would be whatever happened to precede
/// it, and deallocating on that is worse than leaking.
#[doc(hidden)]
pub fn abi_free(ptr: i32) {
    if ptr <= ABI_ALLOC_HEADER as i32 {
        return;
    }
    let base = (ptr as usize - ABI_ALLOC_HEADER) as *mut u8;
    // Safety: `base` was produced by abi_alloc, so the header is ours.
    let total = unsafe { core::ptr::read(base as *const u64) } as usize;
    if total <= ABI_ALLOC_HEADER {
        return;
    }
    if let Ok(layout) = core::alloc::Layout::from_size_align(total, ABI_ALLOC_ALIGN) {
        // Safety: same layout abi_alloc used.
        unsafe { alloc::alloc::dealloc(base, layout) };
    }
}

const ABI_ALLOC_HEADER: usize = 8;
const ABI_ALLOC_ALIGN: usize = 8;

pub use infrix_types;

// Re-export types and macros
pub use infrix_types::{
    self as types, Address, CallResult, Context, Decode, Encode, Error, Event, EventTrait,
    FunctionAbi, Hash, IntoResult, Mutability, Recipient, Signature, SignatureType, Topic, U256,
};

pub use infrix_macros::{call, contract, contract_impl, event, init, storage_map, view};
pub use infrix_macros::{evidenced, governed, require_approval, require_capability, require_role};
pub use infrix_macros::{infrix_fuzz, infrix_test};

/// Programmable Time — temporal primitives for historical queries,
/// self-awareness, and (in future phases) scheduling and simulation.
pub mod temporal;

/// Shadow State — private-by-default contract execution with transparent
/// encryption based on visibility policies.
pub mod shadow;

/// Sentient Contracts — native data feeds, timestamps, and randomness.
pub mod sentient;

/// Shape-Shifting Contracts — adaptive parameter access and shape queries.
///
/// Provides type-safe functions to read the currently active shape's
/// parameters, query shape history, and inspect transition state.
pub mod shapes;

/// Swarm Contracts — shared channels, member state, and coordinated actions.
///
/// Provides functions for reading/writing the shared communication channel,
/// querying other members' state, triggering coordinated actions, and
/// checking the collective immune state.
pub mod swarm;

/// Governance module — intent submission, object management, approvals,
/// trust evaluation, capability/role management, and evidence access
/// from within smart contracts.
pub mod governance;

/// Mission Control — production observability for smart contracts.
///
/// Provides host functions for contracts to read their own metrics:
/// call counts, error rate, gas averages, uptime, anomaly scores, and SLO compliance.
pub mod mission;

/// Contract testing framework.
///
/// Provides `TestContext`, `Receipt`, `QueryResult`, assertion macros, and
/// the `#[infrix_test]` / `#[infrix_fuzz]` attributes for writing contract
/// tests that work both in WASM (via `infrix test`) and natively (via
/// `cargo test`).
pub mod testing;

/// Prelude module for convenient imports
pub mod prelude {
    pub use crate::types::{
        Address, CallResult, Context, Decode, Encode, Error, Event, EventTrait, FunctionAbi, Hash,
        IntoResult, Mutability, Recipient, Signature, SignatureType, Topic, U256,
    };

    pub use crate::{call, contract, contract_impl, event, init, storage_map, view};
    pub use crate::{evidenced, governed, require_approval, require_capability, require_role};

    pub use crate::crypto;
    pub use crate::env;
    pub use crate::events;
    pub use crate::governance;
    pub use crate::l0;
    pub use crate::storage;

    // Reusable, composable components (the OpenZeppelin analogs) — DX P6-2.
    pub use crate::access; // Ownable, AccessControl
    pub use crate::security; // Pausable
    pub use crate::tokens; // acu20::{Token, Acu20}, acu721, acu1155
}

// =============================================================================
// Host Function Declarations (extern "C")
// =============================================================================

#[cfg(target_arch = "wasm32")]
mod host {
    //! Host function declarations for the WASM runtime
    //!
    //! These functions are provided by the Infrix runtime and called by contracts.

    #[link(wasm_import_module = "infrix")]
    extern "C" {
        // Storage operations
        pub fn host_storage_get(key_ptr: *const u8, key_len: u32, value_ptr: *mut u8) -> i32;
        pub fn host_storage_set(
            key_ptr: *const u8,
            key_len: u32,
            value_ptr: *const u8,
            value_len: u32,
        );
        pub fn host_storage_delete(key_ptr: *const u8, key_len: u32);
        pub fn host_storage_has(key_ptr: *const u8, key_len: u32) -> i32;

        // Environment
        pub fn host_env_caller(output_ptr: *mut u8) -> i32;
        pub fn host_env_self_address(output_ptr: *mut u8) -> i32;
        pub fn host_env_owner(output_ptr: *mut u8) -> i32;
        pub fn host_env_block_height() -> u64;
        pub fn host_env_block_time() -> u64;
        pub fn host_env_block_time_nanos() -> u64;
        pub fn host_env_gas_price() -> u64;
        pub fn host_env_tx_nonce() -> u64;
        /// The length written, or a negated result code: BufferTooSmall when it is longer.
        pub fn host_env_tx_data(output_ptr: *mut u8, output_cap: u32) -> i32;
        pub fn host_env_return_data(output_ptr: *mut u8, output_cap: u32) -> i32;
        pub fn host_env_value(output_ptr: *mut u8) -> i32;
        pub fn host_env_gas_remaining() -> u64;
        pub fn host_env_tx_hash(output_ptr: *mut u8) -> i32;
        pub fn host_env_call_depth() -> i32;
        pub fn host_env_is_read_only() -> i32;
        pub fn host_env_gas_used() -> u64;
        pub fn host_env_gas_limit() -> u64;
        pub fn host_env_code_size(url_ptr: *const u8, url_len: u32) -> i64;
        pub fn host_env_code_hash(url_ptr: *const u8, url_len: u32, output_ptr: *mut u8) -> i32;
        pub fn host_env_call_info(output_ptr: *mut u8) -> i32;
        pub fn host_env_tx_info(output_ptr: *mut u8) -> i32;
        /// 32 once the hash is written, or 0 for a block this call can read no hash of.
        pub fn host_env_block_hash(height: u64, output_ptr: *mut u8) -> i32;
        /// 32 once the hash is written, or 0 in the first block.
        pub fn host_env_prev_block_hash(output_ptr: *mut u8) -> i32;
        pub fn host_env_random_seed(output_ptr: *mut u8) -> i32;
        pub fn host_env_block_gas_limit() -> u64;
        /// The length written, or a negated result code.
        pub fn host_env_block_info(output_ptr: *mut u8, output_cap: u32) -> i32;
        pub fn host_env_block_proposer(output_ptr: *mut u8, output_cap: u32) -> i32;
        pub fn host_env_chain_id(output_ptr: *mut u8, output_cap: u32) -> i32;
        pub fn host_authority_signers(
            url_ptr: *const u8,
            url_len: u32,
            output_ptr: *mut u8,
            output_cap: u32,
        ) -> i32;
        pub fn host_authority_is_contract(url_ptr: *const u8, url_len: u32) -> i32;
        pub fn host_l0_get_data_range(
            url_ptr: *const u8,
            url_len: u32,
            start: u64,
            count: u64,
            output_ptr: *mut u8,
            output_cap: u32,
        ) -> i32;
        pub fn host_account_record(
            url_ptr: *const u8,
            url_len: u32,
            output_ptr: *mut u8,
            output_cap: u32,
        ) -> i32;

        // Storage slot arithmetic
        pub fn host_storage_slot(
            base_ptr: *const u8,
            key_ptr: *const u8,
            key_len: u32,
            output_ptr: *mut u8,
        ) -> i32;
        pub fn host_storage_slot_array(base_ptr: *const u8, index: u64, output_ptr: *mut u8)
            -> i32;
        // True only when the host attached a complete intent + plan-step
        // context. A `#[governed]` wrapper must submit a child intent outside
        // that context; treating a missing probe as true would bypass it.
        pub fn host_env_is_governed() -> i32;

        // L0 Account Operations
        pub fn host_l0_get_account(url_ptr: *const u8, url_len: u32, output_ptr: *mut u8) -> i32;
        pub fn host_l0_get_balance(url_ptr: *const u8, url_len: u32, output_ptr: *mut u8) -> i32;
        pub fn host_l0_get_data(
            url_ptr: *const u8,
            url_len: u32,
            entry_hash_ptr: *const u8,
            output_ptr: *mut u8,
        ) -> i32;
        pub fn host_l0_create_account(url_ptr: *const u8, url_len: u32, account_type: u8) -> i32;
        pub fn host_l0_write_data(
            url_ptr: *const u8,
            url_len: u32,
            data_ptr: *const u8,
            data_len: u32,
        ) -> i32;
        pub fn host_l0_transfer(
            from_ptr: *const u8,
            from_len: u32,
            to_ptr: *const u8,
            to_len: u32,
            amount_ptr: *const u8,
        ) -> i32;
        pub fn host_l0_burn_credits(url_ptr: *const u8, url_len: u32, amount: u64) -> i32;

        // Queued writes: each becomes a governed child intent once the call has succeeded
        pub fn host_data_write(
            url_ptr: *const u8,
            url_len: u32,
            parts_ptr: *const u8,
            parts_len: u32,
            memo_ptr: *const u8,
            memo_len: u32,
            scratch: u32,
        ) -> i32;
        pub fn host_data_write_to(
            from_ptr: *const u8,
            from_len: u32,
            to_ptr: *const u8,
            to_len: u32,
            parts_ptr: *const u8,
            parts_len: u32,
        ) -> i32;
        pub fn host_data_create_lite(
            parts_ptr: *const u8,
            parts_len: u32,
            out_ptr: *mut u8,
            out_max: u32,
        ) -> i32;
        pub fn host_account_create_token(
            url_ptr: *const u8,
            url_len: u32,
            token_ptr: *const u8,
            token_len: u32,
            authorities_ptr: *const u8,
            authorities_len: u32,
        ) -> i32;
        pub fn host_account_create_data(
            url_ptr: *const u8,
            url_len: u32,
            authorities_ptr: *const u8,
            authorities_len: u32,
        ) -> i32;
        pub fn host_authority_add(
            url_ptr: *const u8,
            url_len: u32,
            authority_ptr: *const u8,
            authority_len: u32,
        ) -> i32;
        pub fn host_authority_remove(
            url_ptr: *const u8,
            url_len: u32,
            authority_ptr: *const u8,
            authority_len: u32,
        ) -> i32;
        pub fn host_key_page_add_key(
            page_ptr: *const u8,
            page_len: u32,
            key_hash_ptr: *const u8,
            delegate_ptr: *const u8,
            delegate_len: u32,
        ) -> i32;
        pub fn host_key_page_set_delegate(
            page_ptr: *const u8,
            page_len: u32,
            key_hash_ptr: *const u8,
            delegate_ptr: *const u8,
            delegate_len: u32,
        ) -> i32;
        pub fn host_key_page_remove_key(
            page_ptr: *const u8,
            page_len: u32,
            key_hash_ptr: *const u8,
        ) -> i32;
        pub fn host_key_page_set_thresholds(
            page_ptr: *const u8,
            page_len: u32,
            accept: u64,
            reject: u64,
            response: u64,
        ) -> i32;

        // L0 Authority Operations
        pub fn host_l0_get_authority(url_ptr: *const u8, url_len: u32, output_ptr: *mut u8) -> i32;
        pub fn host_l0_check_authority(
            url_ptr: *const u8,
            url_len: u32,
            signer_ptr: *const u8,
            signer_len: u32,
        ) -> i32;

        // Events
        pub fn host_event_emit(
            topics_ptr: *const u8,
            topics_len: u32,
            data_ptr: *const u8,
            data_len: u32,
        );

        // Cryptography
        pub fn host_crypto_sha256(data_ptr: *const u8, data_len: u32, output_ptr: *mut u8);
        pub fn host_crypto_sha3_256(data_ptr: *const u8, data_len: u32, output_ptr: *mut u8);
        pub fn host_crypto_keccak256(data_ptr: *const u8, data_len: u32, output_ptr: *mut u8);
        pub fn host_crypto_blake2b_256(data_ptr: *const u8, data_len: u32, output_ptr: *mut u8);
        pub fn host_crypto_ripemd160(data_ptr: *const u8, data_len: u32, output_ptr: *mut u8);
        pub fn host_crypto_ed25519_verify(
            msg_ptr: *const u8,
            msg_len: u32,
            sig_ptr: *const u8,
            pubkey_ptr: *const u8,
        ) -> i32;
        pub fn host_crypto_secp256k1_verify(
            msg_ptr: *const u8,
            msg_len: u32,
            sig_ptr: *const u8,
            pubkey_ptr: *const u8,
        ) -> i32;
        pub fn host_crypto_secp256k1_recover(
            msg_ptr: *const u8,
            msg_len: u32,
            sig_ptr: *const u8,
            recovery_id: u8,
            output_ptr: *mut u8,
        ) -> i32;
        pub fn host_crypto_bls12_381_verify(
            msg_ptr: *const u8,
            msg_len: u32,
            sig_ptr: *const u8,
            pubkey_ptr: *const u8,
        ) -> i32;
        pub fn host_crypto_sha512(data_ptr: *const u8, data_len: u32, output_ptr: *mut u8);
        pub fn host_crypto_sha3_512(data_ptr: *const u8, data_len: u32, output_ptr: *mut u8);
        pub fn host_crypto_blake2b_512(data_ptr: *const u8, data_len: u32, output_ptr: *mut u8);
        pub fn host_crypto_sha256_multi(
            table_ptr: *const crate::crypto::Segment,
            count: u32,
            output_ptr: *mut u8,
        );
        pub fn host_crypto_keccak256_multi(
            table_ptr: *const crate::crypto::Segment,
            count: u32,
            output_ptr: *mut u8,
        );
        pub fn host_crypto_hmac_sha256(
            key_ptr: *const u8,
            key_len: u32,
            msg_ptr: *const u8,
            msg_len: u32,
            output_ptr: *mut u8,
        );
        pub fn host_crypto_hkdf_sha256(
            ikm_ptr: *const u8,
            ikm_len: u32,
            salt_ptr: *const u8,
            salt_len: u32,
            info_ptr: *const u8,
            info_len: u32,
            output_ptr: *mut u8,
            output_len: u32,
        ) -> i32;
        pub fn host_crypto_ed25519_verify_hash(
            digest_ptr: *const u8,
            sig_ptr: *const u8,
            pubkey_ptr: *const u8,
        ) -> i32;
        pub fn host_crypto_bls12_381_verify_aggregate(
            pubkeys_ptr: *const u8,
            table_ptr: *const crate::crypto::Segment,
            count: u32,
            sig_ptr: *const u8,
        ) -> i32;
        pub fn host_crypto_merkle_verify(
            root_ptr: *const u8,
            leaf_ptr: *const u8,
            index: u64,
            siblings_ptr: *const u8,
            depth: u32,
        ) -> i32;
        pub fn host_crypto_plasma_verify(
            proof_ptr: *const u8,
            proof_len: u32,
            operator_ptr: *const u8,
            operator_len: u32,
            output_ptr: *mut u8,
        ) -> i32;
        pub fn host_crypto_contract_address(
            authority_ptr: *const u8,
            authority_len: u32,
            salt_ptr: *const u8,
            salt_len: u32,
            output_ptr: *mut u8,
        ) -> i32;

        // Cross-contract calls
        pub fn host_call_contract(
            address_ptr: *const u8,
            address_len: u32,
            input_ptr: *const u8,
            input_len: u32,
            output_ptr: *mut u8,
        ) -> i32;
        pub fn host_delegate_call(
            address_ptr: *const u8,
            address_len: u32,
            input_ptr: *const u8,
            input_len: u32,
            output_ptr: *mut u8,
        ) -> i32;

        // Utility
        pub fn host_log(msg_ptr: *const u8, msg_len: u32);
        pub fn host_log_at(level: u32, msg_ptr: *const u8, msg_len: u32) -> i32;
        pub fn host_panic(msg_ptr: *const u8, msg_len: u32) -> !;
        pub fn host_revert(msg_ptr: *const u8, msg_len: u32) -> !;
        pub fn host_assert(condition: i32, msg_ptr: *const u8, msg_len: u32);

        // === Governance Host Functions ===

        // Intent operations

        // Object operations

        // Approval operations

        // Trust operations

        // Capability operations

        // Role operations

        // Evidence operations

        // Policy operations

        // Objects and capabilities: READS the platform serves. A contract may
        // read governance state; it may not initiate a governance write
        // (see the governance module).
        // The canonical contract -> governance channel: a contract may not
        // mutate governed state directly, but it MAY submit a child intent,
        // which runs the full spine and therefore has its own plan, approvals
        // and evidence. Requires the "intent:submit" capability in the
        // contract's manifest.
        pub fn host_intent_submit(
            goal_type_ptr: *const u8,
            goal_type_len: u32,
            params_ptr: *const u8,
            params_len: u32,
            out_id_ptr: *mut u8,
            out_id_max_len: u32,
        ) -> i32;
        // A policy decision about the CALLING contract's own scope. The
        // contract names only the policy TYPE: the scope is pinned by the host
        // and the evaluation context is the platform's, describing this
        // execution as it actually is.
        // Whether the approvals backing the plan this contract is executing
        // under are STILL valid. No argument: a contract can only truthfully be
        // told about its own authorising context.
        //   1 satisfied / 0 not satisfied / negative: could not be answered.
        pub fn host_approvals_satisfied() -> i32;
        pub fn host_policy_evaluate(type_ptr: *const u8, type_len: u32, output_ptr: *mut u8)
            -> i32;
        pub fn host_object_read(
            type_ptr: *const u8,
            type_len: u32,
            id_ptr: *const u8,
            id_len: u32,
            output_ptr: *mut u8,
        ) -> i32;
        pub fn host_object_query(
            type_ptr: *const u8,
            type_len: u32,
            filter_ptr: *const u8,
            filter_len: u32,
            output_ptr: *mut u8,
        ) -> i32;
        pub fn host_capability_query(
            grantee_ptr: *const u8,
            grantee_len: u32,
            output_ptr: *mut u8,
        ) -> i32;
        // Governance: a write is a child intent (it answers the child intent's id); a
        // read is bounded to what the calling contract may see.
        pub fn host_governance_get_intent_status(
            intent_id_ptr: *const u8,
            intent_id_len: u32,
            output_ptr: *mut u8,
            output_max: u32,
        ) -> i32;
        pub fn host_governance_create_object(
            type_ptr: *const u8,
            type_len: u32,
            fields_ptr: *const u8,
            fields_len: u32,
            output_ptr: *mut u8,
            output_max: u32,
        ) -> i32;
        pub fn host_governance_transition_object(
            type_ptr: *const u8,
            type_len: u32,
            id_ptr: *const u8,
            id_len: u32,
            state_ptr: *const u8,
            state_len: u32,
            output_ptr: *mut u8,
            output_max: u32,
        ) -> i32;
        pub fn host_governance_has_capability(
            identity_ptr: *const u8,
            identity_len: u32,
            cap_ptr: *const u8,
            cap_len: u32,
        ) -> i32;
        pub fn host_governance_grant_capability(
            grantee_ptr: *const u8,
            grantee_len: u32,
            caps_ptr: *const u8,
            caps_len: u32,
            target_ptr: *const u8,
            target_len: u32,
            stage_ptr: *const u8,
            stage_len: u32,
            purpose_ptr: *const u8,
            purpose_len: u32,
            output_ptr: *mut u8,
            output_max: u32,
        ) -> i32;
        pub fn host_governance_has_role(
            identity_ptr: *const u8,
            identity_len: u32,
            role_ptr: *const u8,
            role_len: u32,
        ) -> i32;
        pub fn host_governance_require_approval(
            role_ptr: *const u8,
            role_len: u32,
            threshold: u32,
        ) -> i32;
        pub fn host_governance_get_evidence(
            intent_id_ptr: *const u8,
            intent_id_len: u32,
            output_ptr: *mut u8,
            output_max: u32,
        ) -> i32;
        pub fn host_credential_status(id_ptr: *const u8, id_len: u32, output_ptr: *mut u8) -> i32;
        pub fn host_verify_credential(
            id_ptr: *const u8,
            id_len: u32,
            type_ptr: *const u8,
            type_len: u32,
            output_ptr: *mut u8,
        ) -> i32;
        pub fn host_zkp_verify(
            request_ptr: *const u8,
            request_len: u32,
            output_ptr: *mut u8,
        ) -> i32;
        pub fn host_zkp_disclosed_messages(
            request_ptr: *const u8,
            request_len: u32,
            output_ptr: *mut u8,
            output_cap: u32,
        ) -> i32;
    }
}

// Mock host functions for non-WASM builds (testing)
#[cfg(not(target_arch = "wasm32"))]
mod host {
    use core::cell::RefCell;

    #[cfg(feature = "std")]
    use std::collections::HashMap;

    #[cfg(feature = "std")]
    thread_local! {
        static STORAGE: RefCell<HashMap<Vec<u8>, Vec<u8>>> = RefCell::new(HashMap::new());
        static CALLER: RefCell<Vec<u8>> = RefCell::new(vec![0u8; 256]);
        static BLOCK_HEIGHT: RefCell<u64> = RefCell::new(1);
        static GOVERNED_CONTEXT: RefCell<bool> = const { RefCell::new(false) };
        static LAST_INTENT_SUBMISSION: RefCell<Option<(String, Vec<u8>)>> = const { RefCell::new(None) };
        static SELF_ADDRESS: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    }

    pub unsafe fn host_storage_get(key_ptr: *const u8, key_len: u32, value_ptr: *mut u8) -> i32 {
        #[cfg(feature = "std")]
        {
            let key = core::slice::from_raw_parts(key_ptr, key_len as usize);
            STORAGE.with(|s| {
                if let Some(value) = s.borrow().get(key) {
                    core::ptr::copy_nonoverlapping(value.as_ptr(), value_ptr, value.len());
                    value.len() as i32
                } else {
                    -1
                }
            })
        }
        #[cfg(not(feature = "std"))]
        {
            let _ = (key_ptr, key_len, value_ptr);
            -1
        }
    }

    pub unsafe fn host_storage_set(
        key_ptr: *const u8,
        key_len: u32,
        value_ptr: *const u8,
        value_len: u32,
    ) {
        #[cfg(feature = "std")]
        {
            let key = core::slice::from_raw_parts(key_ptr, key_len as usize).to_vec();
            let value = core::slice::from_raw_parts(value_ptr, value_len as usize).to_vec();
            STORAGE.with(|s| s.borrow_mut().insert(key, value));
        }
        #[cfg(not(feature = "std"))]
        {
            let _ = (key_ptr, key_len, value_ptr, value_len);
        }
    }

    pub unsafe fn host_storage_delete(key_ptr: *const u8, key_len: u32) {
        #[cfg(feature = "std")]
        {
            let key = core::slice::from_raw_parts(key_ptr, key_len as usize);
            STORAGE.with(|s| s.borrow_mut().remove(key));
        }
        #[cfg(not(feature = "std"))]
        {
            let _ = (key_ptr, key_len);
        }
    }

    pub unsafe fn host_storage_has(key_ptr: *const u8, key_len: u32) -> i32 {
        #[cfg(feature = "std")]
        {
            let key = core::slice::from_raw_parts(key_ptr, key_len as usize);
            STORAGE.with(|s| if s.borrow().contains_key(key) { 1 } else { 0 })
        }
        #[cfg(not(feature = "std"))]
        {
            let _ = (key_ptr, key_len);
            0
        }
    }

    pub unsafe fn host_env_caller(output_ptr: *mut u8) -> i32 {
        #[cfg(feature = "std")]
        {
            CALLER.with(|c| {
                let caller = c.borrow();
                core::ptr::copy_nonoverlapping(caller.as_ptr(), output_ptr, caller.len());
                caller.len() as i32
            })
        }
        #[cfg(not(feature = "std"))]
        {
            let _ = output_ptr;
            0
        }
    }

    pub unsafe fn host_env_self_address(output_ptr: *mut u8) -> i32 {
        #[cfg(feature = "std")]
        {
            SELF_ADDRESS.with(|addr| {
                let addr = addr.borrow();
                core::ptr::copy_nonoverlapping(addr.as_ptr(), output_ptr, addr.len());
                addr.len() as i32
            })
        }
        #[cfg(not(feature = "std"))]
        {
            let _ = output_ptr;
            0
        }
    }

    /// Sets the address the native host reports as this contract's own. Unset it
    /// is empty, as it always was; a test that needs a realistic call site (the
    /// `contract` a `#[governed]` call names) sets it.
    #[cfg(all(test, feature = "std"))]
    pub(crate) fn set_self_address_for_test(address: &str) {
        SELF_ADDRESS.with(|addr| *addr.borrow_mut() = address.as_bytes().to_vec());
    }

    pub unsafe fn host_env_owner(output_ptr: *mut u8) -> i32 {
        let _ = output_ptr;
        0
    }

    pub unsafe fn host_env_block_height() -> u64 {
        #[cfg(feature = "std")]
        {
            BLOCK_HEIGHT.with(|h| *h.borrow())
        }
        #[cfg(not(feature = "std"))]
        {
            1
        }
    }

    pub unsafe fn host_env_block_time() -> u64 {
        1704067200 // 2024-01-01 00:00:00 UTC
    }

    pub unsafe fn host_env_block_time_nanos() -> u64 {
        host_env_block_time() * 1_000_000_000
    }

    /// The native double runs a call of no act: no price, no number, no input, and no call made before.
    pub unsafe fn host_env_gas_price() -> u64 {
        0
    }

    pub unsafe fn host_env_tx_nonce() -> u64 {
        0
    }

    pub unsafe fn host_env_tx_data(_output_ptr: *mut u8, _output_cap: u32) -> i32 {
        0
    }

    pub unsafe fn host_env_return_data(_output_ptr: *mut u8, _output_cap: u32) -> i32 {
        0
    }

    pub unsafe fn host_env_value(output_ptr: *mut u8) -> i32 {
        // Zero value
        for i in 0..32 {
            *output_ptr.add(i) = 0;
        }
        32
    }

    pub unsafe fn host_env_gas_remaining() -> u64 {
        1_000_000
    }

    pub unsafe fn host_env_is_governed() -> i32 {
        #[cfg(feature = "std")]
        {
            GOVERNED_CONTEXT.with(|governed| i32::from(*governed.borrow()))
        }
        #[cfg(not(feature = "std"))]
        {
            0
        }
    }

    #[cfg(all(test, feature = "std"))]
    pub(crate) fn set_governed_context_for_test(governed: bool) {
        GOVERNED_CONTEXT.with(|value| *value.borrow_mut() = governed);
    }

    /// The native host cannot run a spine, so it refuses every child intent. It
    /// RECORDS what was submitted first, so a test can inspect the goal type and
    /// the parameter map a real call site (the `#[governed]` expansion, say)
    /// handed to the host, rather than trusting a description of it.
    pub unsafe fn host_intent_submit(
        goal_type_ptr: *const u8,
        goal_type_len: u32,
        params_ptr: *const u8,
        params_len: u32,
        _out_id_ptr: *mut u8,
        _out_id_max_len: u32,
    ) -> i32 {
        #[cfg(feature = "std")]
        {
            let goal = core::slice::from_raw_parts(goal_type_ptr, goal_type_len as usize);
            let params = core::slice::from_raw_parts(params_ptr, params_len as usize);
            LAST_INTENT_SUBMISSION.with(|last| {
                *last.borrow_mut() =
                    Some((String::from_utf8_lossy(goal).into_owned(), params.to_vec()));
            });
        }
        #[cfg(not(feature = "std"))]
        {
            let _ = (goal_type_ptr, goal_type_len, params_ptr, params_len);
        }
        -1
    }

    /// The most recent child intent this thread submitted to the native host:
    /// (goal type, parameter-map bytes).
    #[cfg(all(test, feature = "std"))]
    pub(crate) fn last_intent_submission_for_test() -> Option<(String, Vec<u8>)> {
        LAST_INTENT_SUBMISSION.with(|last| last.borrow_mut().take())
    }

    pub unsafe fn host_approvals_satisfied() -> i32 {
        -1
    }

    pub unsafe fn host_policy_evaluate(
        _type_ptr: *const u8,
        _type_len: u32,
        _output_ptr: *mut u8,
    ) -> i32 {
        -1
    }

    pub unsafe fn host_object_read(
        _type_ptr: *const u8,
        _type_len: u32,
        _id_ptr: *const u8,
        _id_len: u32,
        _output_ptr: *mut u8,
    ) -> i32 {
        -1
    }

    pub unsafe fn host_object_query(
        _type_ptr: *const u8,
        _type_len: u32,
        _filter_ptr: *const u8,
        _filter_len: u32,
        _output_ptr: *mut u8,
    ) -> i32 {
        -1
    }

    pub unsafe fn host_capability_query(
        _grantee_ptr: *const u8,
        _grantee_len: u32,
        _output_ptr: *mut u8,
    ) -> i32 {
        -1
    }

    pub unsafe fn host_governance_get_intent_status(
        _intent_id_ptr: *const u8,
        _intent_id_len: u32,
        _output_ptr: *mut u8,
        _output_max: u32,
    ) -> i32 {
        -1
    }

    pub unsafe fn host_governance_create_object(
        _type_ptr: *const u8,
        _type_len: u32,
        _fields_ptr: *const u8,
        _fields_len: u32,
        _output_ptr: *mut u8,
        _output_max: u32,
    ) -> i32 {
        -1
    }

    pub unsafe fn host_governance_transition_object(
        _type_ptr: *const u8,
        _type_len: u32,
        _id_ptr: *const u8,
        _id_len: u32,
        _state_ptr: *const u8,
        _state_len: u32,
        _output_ptr: *mut u8,
        _output_max: u32,
    ) -> i32 {
        -1
    }

    pub unsafe fn host_governance_has_capability(
        _identity_ptr: *const u8,
        _identity_len: u32,
        _cap_ptr: *const u8,
        _cap_len: u32,
    ) -> i32 {
        -1
    }

    pub unsafe fn host_governance_grant_capability(
        _grantee_ptr: *const u8,
        _grantee_len: u32,
        _caps_ptr: *const u8,
        _caps_len: u32,
        _target_ptr: *const u8,
        _target_len: u32,
        _stage_ptr: *const u8,
        _stage_len: u32,
        _purpose_ptr: *const u8,
        _purpose_len: u32,
        _output_ptr: *mut u8,
        _output_max: u32,
    ) -> i32 {
        -1
    }

    pub unsafe fn host_governance_has_role(
        _identity_ptr: *const u8,
        _identity_len: u32,
        _role_ptr: *const u8,
        _role_len: u32,
    ) -> i32 {
        -1
    }

    pub unsafe fn host_governance_require_approval(
        _role_ptr: *const u8,
        _role_len: u32,
        _threshold: u32,
    ) -> i32 {
        -1
    }

    pub unsafe fn host_governance_get_evidence(
        _intent_id_ptr: *const u8,
        _intent_id_len: u32,
        _output_ptr: *mut u8,
        _output_max: u32,
    ) -> i32 {
        -1
    }

    pub unsafe fn host_credential_status(
        _id_ptr: *const u8,
        _id_len: u32,
        _output_ptr: *mut u8,
    ) -> i32 {
        -1
    }

    pub unsafe fn host_verify_credential(
        _id_ptr: *const u8,
        _id_len: u32,
        _type_ptr: *const u8,
        _type_len: u32,
        _output_ptr: *mut u8,
    ) -> i32 {
        -1
    }

    pub unsafe fn host_zkp_verify(
        _request_ptr: *const u8,
        _request_len: u32,
        _output_ptr: *mut u8,
    ) -> i32 {
        -1
    }

    pub unsafe fn host_zkp_disclosed_messages(
        _request_ptr: *const u8,
        _request_len: u32,
        _output_ptr: *mut u8,
        _output_cap: u32,
    ) -> i32 {
        -1
    }

    pub unsafe fn host_env_tx_hash(output_ptr: *mut u8) -> i32 {
        for i in 0..32 {
            *output_ptr.add(i) = 0;
        }
        32
    }

    // The native double runs one top-level, writable call with no deployed code.
    pub unsafe fn host_env_call_depth() -> i32 {
        0
    }

    pub unsafe fn host_env_is_read_only() -> i32 {
        0
    }

    pub unsafe fn host_env_gas_used() -> u64 {
        0
    }

    pub unsafe fn host_env_gas_limit() -> u64 {
        1_000_000
    }

    pub unsafe fn host_env_code_size(_url_ptr: *const u8, _url_len: u32) -> i64 {
        0
    }

    pub unsafe fn host_env_code_hash(
        _url_ptr: *const u8,
        _url_len: u32,
        _output_ptr: *mut u8,
    ) -> i32 {
        0
    }

    pub unsafe fn host_env_call_info(_output_ptr: *mut u8) -> i32 {
        0
    }

    pub unsafe fn host_env_tx_info(_output_ptr: *mut u8) -> i32 {
        0
    }

    /// The native double runs in the first block: there is none before it.
    pub unsafe fn host_env_block_hash(_height: u64, _output_ptr: *mut u8) -> i32 {
        0
    }

    pub unsafe fn host_env_prev_block_hash(_output_ptr: *mut u8) -> i32 {
        0
    }

    pub unsafe fn host_env_random_seed(_output_ptr: *mut u8) -> i32 {
        panic_native_block("random_seed")
    }

    pub unsafe fn host_env_block_gas_limit() -> u64 {
        panic_native_block("block_gas_limit")
    }

    pub unsafe fn host_env_block_info(_output_ptr: *mut u8, _output_cap: u32) -> i32 {
        panic_native_block("block_info_json")
    }

    pub unsafe fn host_env_block_proposer(_output_ptr: *mut u8, _output_cap: u32) -> i32 {
        panic_native_block("block_proposer")
    }

    pub unsafe fn host_env_chain_id(_output_ptr: *mut u8, _output_cap: u32) -> i32 {
        panic_native_block("chain_id")
    }

    fn panic_native_block(function: &str) -> ! {
        panic!("{function}: a block's record is only available in the Infrix WASM runtime")
    }

    /// The native double holds no accounts: AccountNotFound.
    pub unsafe fn host_authority_signers(
        _url_ptr: *const u8,
        _url_len: u32,
        _output_ptr: *mut u8,
        _output_cap: u32,
    ) -> i32 {
        -6
    }

    /// The native double holds no accounts, so the contract is an authority of none.
    pub unsafe fn host_authority_is_contract(_url_ptr: *const u8, _url_len: u32) -> i32 {
        0
    }

    pub unsafe fn host_l0_get_data_range(
        _url_ptr: *const u8,
        _url_len: u32,
        _start: u64,
        _count: u64,
        _output_ptr: *mut u8,
        _output_cap: u32,
    ) -> i32 {
        -6
    }

    /// The native double holds no accounts: AccountNotFound.
    pub unsafe fn host_account_record(
        _url_ptr: *const u8,
        _url_len: u32,
        _output_ptr: *mut u8,
        _output_cap: u32,
    ) -> i32 {
        -6
    }

    pub unsafe fn host_storage_slot(
        base_ptr: *const u8,
        key_ptr: *const u8,
        key_len: u32,
        output_ptr: *mut u8,
    ) -> i32 {
        if key_len > 256 {
            return -1;
        }
        let mut hasher = Keccak256::new();
        hasher.update(core::slice::from_raw_parts(key_ptr, key_len as usize));
        hasher.update(core::slice::from_raw_parts(base_ptr, 32));
        let digest = hasher.finalize();
        core::ptr::copy_nonoverlapping(digest.as_ptr(), output_ptr, 32);
        32
    }

    pub unsafe fn host_storage_slot_array(
        base_ptr: *const u8,
        index: u64,
        output_ptr: *mut u8,
    ) -> i32 {
        let mut slot = [0u8; 32];
        slot.copy_from_slice(&Keccak256::digest(core::slice::from_raw_parts(
            base_ptr, 32,
        )));
        let mut add = index as u128;
        for byte in slot.iter_mut().rev() {
            add += *byte as u128;
            *byte = add as u8;
            add >>= 8;
        }
        core::ptr::copy_nonoverlapping(slot.as_ptr(), output_ptr, 32);
        32
    }

    pub unsafe fn host_l0_get_account(
        _url_ptr: *const u8,
        _url_len: u32,
        _output_ptr: *mut u8,
    ) -> i32 {
        -1 // Not found in mock
    }

    pub unsafe fn host_l0_get_balance(
        _url_ptr: *const u8,
        _url_len: u32,
        _output_ptr: *mut u8,
    ) -> i32 {
        -1
    }

    pub unsafe fn host_l0_get_data(
        _url_ptr: *const u8,
        _url_len: u32,
        _entry_hash_ptr: *const u8,
        _output_ptr: *mut u8,
    ) -> i32 {
        -1
    }

    pub unsafe fn host_l0_create_account(
        _url_ptr: *const u8,
        _url_len: u32,
        _account_type: u8,
    ) -> i32 {
        -1
    }

    pub unsafe fn host_l0_write_data(
        _url_ptr: *const u8,
        _url_len: u32,
        _data_ptr: *const u8,
        _data_len: u32,
    ) -> i32 {
        -1
    }

    pub unsafe fn host_l0_transfer(
        _from_ptr: *const u8,
        _from_len: u32,
        _to_ptr: *const u8,
        _to_len: u32,
        _amount_ptr: *const u8,
    ) -> i32 {
        -1
    }

    pub unsafe fn host_l0_burn_credits(_url_ptr: *const u8, _url_len: u32, _amount: u64) -> i32 {
        -1
    }

    pub unsafe fn host_data_write(
        _url_ptr: *const u8,
        _url_len: u32,
        _parts_ptr: *const u8,
        _parts_len: u32,
        _memo_ptr: *const u8,
        _memo_len: u32,
        _scratch: u32,
    ) -> i32 {
        -1
    }

    pub unsafe fn host_data_write_to(
        _from_ptr: *const u8,
        _from_len: u32,
        _to_ptr: *const u8,
        _to_len: u32,
        _parts_ptr: *const u8,
        _parts_len: u32,
    ) -> i32 {
        -1
    }

    pub unsafe fn host_data_create_lite(
        _parts_ptr: *const u8,
        _parts_len: u32,
        _out_ptr: *mut u8,
        _out_max: u32,
    ) -> i32 {
        -1
    }

    pub unsafe fn host_account_create_token(
        _url_ptr: *const u8,
        _url_len: u32,
        _token_ptr: *const u8,
        _token_len: u32,
        _authorities_ptr: *const u8,
        _authorities_len: u32,
    ) -> i32 {
        -1
    }

    pub unsafe fn host_account_create_data(
        _url_ptr: *const u8,
        _url_len: u32,
        _authorities_ptr: *const u8,
        _authorities_len: u32,
    ) -> i32 {
        -1
    }

    pub unsafe fn host_authority_add(
        _url_ptr: *const u8,
        _url_len: u32,
        _authority_ptr: *const u8,
        _authority_len: u32,
    ) -> i32 {
        -1
    }

    pub unsafe fn host_authority_remove(
        _url_ptr: *const u8,
        _url_len: u32,
        _authority_ptr: *const u8,
        _authority_len: u32,
    ) -> i32 {
        -1
    }

    pub unsafe fn host_key_page_add_key(
        _page_ptr: *const u8,
        _page_len: u32,
        _key_hash_ptr: *const u8,
        _delegate_ptr: *const u8,
        _delegate_len: u32,
    ) -> i32 {
        -1
    }

    pub unsafe fn host_key_page_set_delegate(
        _page_ptr: *const u8,
        _page_len: u32,
        _key_hash_ptr: *const u8,
        _delegate_ptr: *const u8,
        _delegate_len: u32,
    ) -> i32 {
        -1
    }

    pub unsafe fn host_key_page_remove_key(
        _page_ptr: *const u8,
        _page_len: u32,
        _key_hash_ptr: *const u8,
    ) -> i32 {
        -1
    }

    pub unsafe fn host_key_page_set_thresholds(
        _page_ptr: *const u8,
        _page_len: u32,
        _accept: u64,
        _reject: u64,
        _response: u64,
    ) -> i32 {
        -1
    }

    pub unsafe fn host_l0_get_authority(
        _url_ptr: *const u8,
        _url_len: u32,
        _output_ptr: *mut u8,
    ) -> i32 {
        -1
    }

    pub unsafe fn host_l0_check_authority(
        _url_ptr: *const u8,
        _url_len: u32,
        _signer_ptr: *const u8,
        _signer_len: u32,
    ) -> i32 {
        0
    }

    pub unsafe fn host_event_emit(
        _topics_ptr: *const u8,
        _topics_len: u32,
        _data_ptr: *const u8,
        _data_len: u32,
    ) {
        // No-op in mock
    }

    // P0-003 (2026-05-02): the std/test host crypto mocks now compute
    // real digests + verify real signatures rather than zeroing
    // outputs and unconditionally returning 1. Pre-closure, every
    // mock returned all-zero hashes and "valid" for every signature
    // — a failure mode that trained contract authors into unsafe
    // assumptions (the test-mode path could never catch a bad
    // signature or a wrong digest). The mocks below now match the
    // wasm32 host's contract on the non-wasm32 (test) target.
    //
    // wasm32 builds keep the extern "C" host imports defined above;
    // operators wire real implementations on the host side.

    use blake2::{
        digest::consts::{U32, U64},
        Blake2b,
    };
    use ed25519_dalek::{
        Signature as Ed25519Signature, Verifier as _, VerifyingKey as Ed25519VerifyingKey,
    };
    use k256::ecdsa::{
        signature::hazmat::PrehashVerifier as _, RecoveryId, Signature as K256Signature,
        VerifyingKey as K256VerifyingKey,
    };
    use ripemd::Ripemd160;
    use sha2::{Digest as _, Sha256, Sha512};
    use sha3::{Keccak256, Sha3_256, Sha3_512};

    pub unsafe fn host_crypto_sha256(data_ptr: *const u8, data_len: u32, output_ptr: *mut u8) {
        let data = core::slice::from_raw_parts(data_ptr, data_len as usize);
        let digest = Sha256::digest(data);
        core::ptr::copy_nonoverlapping(digest.as_ptr(), output_ptr, 32);
    }

    pub unsafe fn host_crypto_sha3_256(data_ptr: *const u8, data_len: u32, output_ptr: *mut u8) {
        let data = core::slice::from_raw_parts(data_ptr, data_len as usize);
        let digest = Sha3_256::digest(data);
        core::ptr::copy_nonoverlapping(digest.as_ptr(), output_ptr, 32);
    }

    pub unsafe fn host_crypto_keccak256(data_ptr: *const u8, data_len: u32, output_ptr: *mut u8) {
        let data = core::slice::from_raw_parts(data_ptr, data_len as usize);
        let digest = Keccak256::digest(data);
        core::ptr::copy_nonoverlapping(digest.as_ptr(), output_ptr, 32);
    }

    pub unsafe fn host_crypto_blake2b_256(data_ptr: *const u8, data_len: u32, output_ptr: *mut u8) {
        let data = core::slice::from_raw_parts(data_ptr, data_len as usize);
        let mut hasher = Blake2b::<U32>::new();
        hasher.update(data);
        let digest = hasher.finalize();
        core::ptr::copy_nonoverlapping(digest.as_ptr(), output_ptr, 32);
    }

    pub unsafe fn host_crypto_ripemd160(data_ptr: *const u8, data_len: u32, output_ptr: *mut u8) {
        let data = core::slice::from_raw_parts(data_ptr, data_len as usize);
        let digest = Ripemd160::digest(data);
        core::ptr::copy_nonoverlapping(digest.as_ptr(), output_ptr, 20);
    }

    pub unsafe fn host_crypto_ed25519_verify(
        msg_ptr: *const u8,
        msg_len: u32,
        sig_ptr: *const u8,
        pubkey_ptr: *const u8,
    ) -> i32 {
        let msg = core::slice::from_raw_parts(msg_ptr, msg_len as usize);
        let sig_bytes = core::slice::from_raw_parts(sig_ptr, 64);
        let pubkey_bytes = core::slice::from_raw_parts(pubkey_ptr, 32);
        let mut pubkey_arr = [0u8; 32];
        pubkey_arr.copy_from_slice(pubkey_bytes);
        let verifying_key = match Ed25519VerifyingKey::from_bytes(&pubkey_arr) {
            Ok(k) => k,
            Err(_) => return 0,
        };
        let mut sig_arr = [0u8; 64];
        sig_arr.copy_from_slice(sig_bytes);
        let signature = Ed25519Signature::from_bytes(&sig_arr);
        match verifying_key.verify(msg, &signature) {
            Ok(()) => 1,
            Err(_) => 0,
        }
    }

    pub unsafe fn host_crypto_secp256k1_verify(
        msg_ptr: *const u8,
        msg_len: u32,
        sig_ptr: *const u8,
        pubkey_ptr: *const u8,
    ) -> i32 {
        // The node's scheme: ECDSA over the SHA-256 of the message, whatever its
        // length (secp256k1-sha256-der-or-compact). This host verified the
        // message AS a digest, so a contract that hashed first passed its own
        // tests and was refused by every node.
        let msg = core::slice::from_raw_parts(msg_ptr, msg_len as usize);
        let sig_bytes = core::slice::from_raw_parts(sig_ptr, 64);
        let pubkey_bytes = core::slice::from_raw_parts(pubkey_ptr, 33);

        let signature = match K256Signature::from_slice(sig_bytes) {
            Ok(s) => s,
            Err(_) => return 0,
        };
        let verifying_key = match K256VerifyingKey::from_sec1_bytes(pubkey_bytes) {
            Ok(k) => k,
            Err(_) => return 0,
        };
        match verifying_key.verify_prehash(&Sha256::digest(msg), &signature) {
            Ok(()) => 1,
            Err(_) => 0,
        }
    }

    pub unsafe fn host_crypto_secp256k1_recover(
        msg_ptr: *const u8,
        msg_len: u32,
        sig_ptr: *const u8,
        recovery_id: u8,
        output_ptr: *mut u8,
    ) -> i32 {
        // Like verify, the caller supplies the pre-hashed 32-byte
        // digest. Output is the canonical 65-byte uncompressed SEC1
        // public key (0x04 || X || Y).
        if msg_len != 32 {
            return -1;
        }
        let msg = core::slice::from_raw_parts(msg_ptr, 32);
        let sig_bytes = core::slice::from_raw_parts(sig_ptr, 64);

        let signature = match K256Signature::from_slice(sig_bytes) {
            Ok(s) => s,
            Err(_) => return -1,
        };
        let recid = match RecoveryId::try_from(recovery_id) {
            Ok(r) => r,
            Err(_) => return -1,
        };
        let recovered = match K256VerifyingKey::recover_from_prehash(msg, &signature, recid) {
            Ok(k) => k,
            Err(_) => return -1,
        };
        let encoded = recovered.to_encoded_point(false);
        let bytes = encoded.as_bytes();
        if bytes.len() != 65 {
            return -1;
        }
        core::ptr::copy_nonoverlapping(bytes.as_ptr(), output_ptr, 65);
        65
    }

    pub unsafe fn host_crypto_bls12_381_verify(
        _msg_ptr: *const u8,
        _msg_len: u32,
        _sig_ptr: *const u8,
        _pubkey_ptr: *const u8,
    ) -> i32 {
        // P0-003 documented error path: the std/test mock host does
        // NOT verify BLS12-381 signatures. Returning 0 (invalid) is
        // the fail-closed posture every other host crypto mock now
        // follows on bad input — the test surface refuses to produce
        // an unconditional "valid" verdict. wasm32 builds reach a
        // real BLS12-381 verifier through the host import.
        0
    }

    unsafe fn bytes<'a>(ptr: *const u8, len: u32) -> &'a [u8] {
        if len == 0 {
            return &[];
        }
        core::slice::from_raw_parts(ptr, len as usize)
    }

    unsafe fn segments<'a>(
        table: *const crate::crypto::Segment,
        count: u32,
    ) -> &'a [crate::crypto::Segment] {
        assert!(
            count <= 1024,
            "a host call reads up to 1024 segments, not {count}"
        );
        if count == 0 {
            return &[];
        }
        core::slice::from_raw_parts(table, count as usize)
    }

    unsafe fn put(output_ptr: *mut u8, data: &[u8]) {
        core::ptr::copy_nonoverlapping(data.as_ptr(), output_ptr, data.len());
    }

    pub unsafe fn host_crypto_sha512(data_ptr: *const u8, data_len: u32, output_ptr: *mut u8) {
        put(output_ptr, &Sha512::digest(bytes(data_ptr, data_len)));
    }

    pub unsafe fn host_crypto_sha3_512(data_ptr: *const u8, data_len: u32, output_ptr: *mut u8) {
        put(output_ptr, &Sha3_512::digest(bytes(data_ptr, data_len)));
    }

    pub unsafe fn host_crypto_blake2b_512(data_ptr: *const u8, data_len: u32, output_ptr: *mut u8) {
        put(
            output_ptr,
            &Blake2b::<U64>::digest(bytes(data_ptr, data_len)),
        );
    }

    pub unsafe fn host_crypto_sha256_multi(
        table_ptr: *const crate::crypto::Segment,
        count: u32,
        output_ptr: *mut u8,
    ) {
        let mut h = Sha256::new();
        for s in segments(table_ptr, count) {
            h.update(bytes(s.ptr, s.len));
        }
        put(output_ptr, &h.finalize());
    }

    pub unsafe fn host_crypto_keccak256_multi(
        table_ptr: *const crate::crypto::Segment,
        count: u32,
        output_ptr: *mut u8,
    ) {
        let mut h = Keccak256::new();
        for s in segments(table_ptr, count) {
            h.update(bytes(s.ptr, s.len));
        }
        put(output_ptr, &h.finalize());
    }

    /// HMAC-SHA256 (RFC 2104) of the parts one after another.
    fn hmac_sha256(key: &[u8], parts: &[&[u8]]) -> [u8; 32] {
        let mut block = [0u8; 64];
        if key.len() > 64 {
            block[..32].copy_from_slice(&Sha256::digest(key));
        } else {
            block[..key.len()].copy_from_slice(key);
        }
        let mut inner = Sha256::new();
        inner.update(block.map(|b| b ^ 0x36));
        for p in parts {
            inner.update(p);
        }
        let mut outer = Sha256::new();
        outer.update(block.map(|b| b ^ 0x5c));
        outer.update(inner.finalize());
        outer.finalize().into()
    }

    pub unsafe fn host_crypto_hmac_sha256(
        key_ptr: *const u8,
        key_len: u32,
        msg_ptr: *const u8,
        msg_len: u32,
        output_ptr: *mut u8,
    ) {
        put(
            output_ptr,
            &hmac_sha256(bytes(key_ptr, key_len), &[bytes(msg_ptr, msg_len)]),
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub unsafe fn host_crypto_hkdf_sha256(
        ikm_ptr: *const u8,
        ikm_len: u32,
        salt_ptr: *const u8,
        salt_len: u32,
        info_ptr: *const u8,
        info_len: u32,
        output_ptr: *mut u8,
        output_len: u32,
    ) -> i32 {
        if output_len == 0 || output_len > 255 * 32 {
            return -1;
        }
        // an absent salt is 32 zeros, which HMAC pads to the same block as an empty key
        let prk = hmac_sha256(bytes(salt_ptr, salt_len), &[bytes(ikm_ptr, ikm_len)]);
        let output = core::slice::from_raw_parts_mut(output_ptr, output_len as usize);
        let mut block = [0u8; 32];
        for (i, chunk) in output.chunks_mut(32).enumerate() {
            let previous: &[u8] = if i == 0 { &[] } else { &block };
            block = hmac_sha256(&prk, &[previous, bytes(info_ptr, info_len), &[i as u8 + 1]]);
            chunk.copy_from_slice(&block[..chunk.len()]);
        }
        output_len as i32
    }

    pub unsafe fn host_crypto_ed25519_verify_hash(
        digest_ptr: *const u8,
        sig_ptr: *const u8,
        pubkey_ptr: *const u8,
    ) -> i32 {
        host_crypto_ed25519_verify(digest_ptr, 32, sig_ptr, pubkey_ptr)
    }

    pub unsafe fn host_crypto_bls12_381_verify_aggregate(
        _pubkeys_ptr: *const u8,
        table_ptr: *const crate::crypto::Segment,
        count: u32,
        _sig_ptr: *const u8,
    ) -> i32 {
        // The refusals are the node's; the verdict is "not verified", as
        // host_crypto_bls12_381_verify's is here and for its reason.
        if count == 0 || count > 1024 {
            return -1;
        }
        let messages = segments(table_ptr, count);
        for (i, a) in messages.iter().enumerate() {
            if messages[..i]
                .iter()
                .any(|b| bytes(a.ptr, a.len) == bytes(b.ptr, b.len))
            {
                return -1;
            }
        }
        0
    }

    fn merkle_holds(root: &[u8], leaf: &[u8], index: u64, siblings: &[u8]) -> bool {
        let depth = siblings.len() / 32;
        if depth < 64 && index >> depth != 0 {
            return false;
        }
        let mut at: [u8; 32] = leaf.try_into().expect("a 32-byte leaf");
        for (i, sibling) in siblings.chunks(32).enumerate() {
            let mut h = Sha256::new();
            if index >> i & 1 == 0 {
                h.update(at);
                h.update(sibling);
            } else {
                h.update(sibling);
                h.update(at);
            }
            at = h.finalize().into();
        }
        at == root
    }

    pub unsafe fn host_crypto_merkle_verify(
        root_ptr: *const u8,
        leaf_ptr: *const u8,
        index: u64,
        siblings_ptr: *const u8,
        depth: u32,
    ) -> i32 {
        if depth > 64 {
            return -1;
        }
        let siblings = bytes(siblings_ptr, depth * 32);
        merkle_holds(bytes(root_ptr, 32), bytes(leaf_ptr, 32), index, siblings) as i32
    }

    pub unsafe fn host_crypto_plasma_verify(
        proof_ptr: *const u8,
        proof_len: u32,
        operator_ptr: *const u8,
        operator_len: u32,
        output_ptr: *mut u8,
    ) -> i32 {
        let (p, operator) = (
            bytes(proof_ptr, proof_len),
            bytes(operator_ptr, operator_len),
        );
        if !matches!(operator.len(), 32 | 33 | 65) || p.len() < 76 {
            return -1;
        }
        let depth = u16::from_be_bytes([p[73], p[74]]) as usize;
        if depth > 64 || p.len() < 75 + depth * 32 + 1 {
            return -1;
        }
        let (siblings, rest) = p[75..].split_at(depth * 32);
        let key_len = rest[0] as usize;
        if rest.len() < 1 + key_len {
            return -1;
        }
        let (key, sig) = rest[1..].split_at(key_len);
        let (root, leaf) = (&p[1..33], &p[33..65]);
        let signed = match (p[0], sig.len()) {
            (1, 64) if key_len == 32 => {
                host_crypto_ed25519_verify(root.as_ptr(), 32, sig.as_ptr(), key.as_ptr()) == 1
            }
            (2, 64 | 65) => match K256VerifyingKey::from_sec1_bytes(key) {
                Ok(k) => K256Signature::from_slice(&sig[..64])
                    .map(|s| k.verify_prehash(root, &s).is_ok())
                    .unwrap_or(false),
                Err(_) => return -1,
            },
            _ => return -1,
        };
        let index = u64::from_be_bytes(p[65..73].try_into().expect("8 bytes"));
        if !signed || key != operator || !merkle_holds(root, leaf, index, siblings) {
            return 0;
        }
        put(output_ptr, &p[1..73]);
        1
    }

    pub unsafe fn host_crypto_contract_address(
        authority_ptr: *const u8,
        authority_len: u32,
        salt_ptr: *const u8,
        salt_len: u32,
        output_ptr: *mut u8,
    ) -> i32 {
        let salt = bytes(salt_ptr, salt_len);
        let authority = match core::str::from_utf8(bytes(authority_ptr, authority_len)) {
            Ok(a) => a.strip_prefix("acc://").unwrap_or(a),
            Err(_) => return -1,
        };
        if salt.is_empty() || salt.len() > 32 || authority.is_empty() || authority.starts_with('/')
        {
            return -1;
        }
        let mut padded = [0u8; 32];
        padded[..salt.len()].copy_from_slice(salt);
        let mut h = Sha256::new();
        h.update(b"infrix:contract:v1acc://");
        h.update(authority.as_bytes());
        h.update(padded);
        let mut address = std::string::String::from("acc://c");
        for b in &h.finalize()[..20] {
            address.push_str(&std::format!("{b:02x}"));
        }
        address.push_str(".acme");
        put(output_ptr, address.as_bytes());
        address.len() as i32
    }

    pub unsafe fn host_call_contract(
        _address_ptr: *const u8,
        _address_len: u32,
        _input_ptr: *const u8,
        _input_len: u32,
        _output_ptr: *mut u8,
    ) -> i32 {
        -1 // Not implemented in mock
    }

    pub unsafe fn host_delegate_call(
        _address_ptr: *const u8,
        _address_len: u32,
        _input_ptr: *const u8,
        _input_len: u32,
        _output_ptr: *mut u8,
    ) -> i32 {
        -1
    }

    pub unsafe fn host_log(msg_ptr: *const u8, msg_len: u32) {
        #[cfg(feature = "std")]
        {
            let msg = core::slice::from_raw_parts(msg_ptr, msg_len as usize);
            if let Ok(s) = core::str::from_utf8(msg) {
                println!("[CONTRACT LOG] {}", s);
            }
        }
        #[cfg(not(feature = "std"))]
        {
            let _ = (msg_ptr, msg_len);
        }
    }

    pub unsafe fn host_log_at(_level: u32, msg_ptr: *const u8, msg_len: u32) -> i32 {
        host_log(msg_ptr, msg_len);
        0
    }

    pub unsafe fn host_panic(msg_ptr: *const u8, msg_len: u32) -> ! {
        host_revert(msg_ptr, msg_len)
    }

    pub unsafe fn host_revert(msg_ptr: *const u8, msg_len: u32) -> ! {
        #[cfg(feature = "std")]
        {
            let msg = core::slice::from_raw_parts(msg_ptr, msg_len as usize);
            if let Ok(s) = core::str::from_utf8(msg) {
                panic!("Contract reverted: {}", s);
            } else {
                panic!("Contract reverted");
            }
        }
        #[cfg(not(feature = "std"))]
        {
            let _ = (msg_ptr, msg_len);
            loop {}
        }
    }

    pub unsafe fn host_assert(condition: i32, msg_ptr: *const u8, msg_len: u32) {
        if condition == 0 {
            host_revert(msg_ptr, msg_len);
        }
    }

    // Governance host function mocks
}

// =============================================================================
// Storage Module
// =============================================================================

/// Storage operations for contract state
pub mod storage {
    use super::*;

    /// Maximum storage value size
    pub const MAX_VALUE_SIZE: usize = 65536;

    /// The slot of a mapping entry: keccak256(key, base), Solidity's layout. `None` for a key longer
    /// than a storage key may be. Needs the hashing capability.
    pub fn mapping_slot(base: &[u8; 32], key: &[u8]) -> Option<[u8; 32]> {
        let mut slot = [0u8; 32];
        let n = unsafe {
            host::host_storage_slot(
                base.as_ptr(),
                key.as_ptr(),
                key.len() as u32,
                slot.as_mut_ptr(),
            )
        };
        if n == 32 {
            Some(slot)
        } else {
            None
        }
    }

    /// The slot of an array element: keccak256(base) + index. Needs the hashing capability.
    pub fn array_slot(base: &[u8; 32], index: u64) -> [u8; 32] {
        let mut slot = [0u8; 32];
        let _ = unsafe { host::host_storage_slot_array(base.as_ptr(), index, slot.as_mut_ptr()) };
        slot
    }

    /// Get a value from storage
    ///
    /// Returns `None` if the key doesn't exist.
    ///
    /// # Example
    ///
    /// ```ignore
    /// let balance: Option<U256> = storage::get(b"balance");
    /// ```
    #[cfg(feature = "alloc")]
    pub fn get(key: &[u8]) -> Option<alloc::vec::Vec<u8>> {
        let mut buffer = alloc::vec![0u8; MAX_VALUE_SIZE];
        let result =
            unsafe { host::host_storage_get(key.as_ptr(), key.len() as u32, buffer.as_mut_ptr()) };

        if result < 0 {
            None
        } else {
            buffer.truncate(result as usize);
            Some(buffer)
        }
    }

    /// Get a value from storage into a fixed-size buffer
    ///
    /// Returns the number of bytes read, or `None` if the key doesn't exist.
    pub fn get_into(key: &[u8], buffer: &mut [u8]) -> Option<usize> {
        let result =
            unsafe { host::host_storage_get(key.as_ptr(), key.len() as u32, buffer.as_mut_ptr()) };

        if result < 0 {
            None
        } else {
            Some(result as usize)
        }
    }

    /// Get and decode a value from storage
    pub fn get_decoded<T: Decode>(key: &[u8]) -> Option<T> {
        let mut buffer = [0u8; MAX_VALUE_SIZE];
        let result =
            unsafe { host::host_storage_get(key.as_ptr(), key.len() as u32, buffer.as_mut_ptr()) };

        if result < 0 {
            None
        } else {
            T::decode(&buffer[..result as usize]).ok()
        }
    }

    /// Set a value in storage
    ///
    /// # Example
    ///
    /// ```ignore
    /// storage::set(b"balance", &U256::from(100).to_bytes());
    /// ```
    pub fn set(key: &[u8], value: &[u8]) {
        unsafe {
            host::host_storage_set(
                key.as_ptr(),
                key.len() as u32,
                value.as_ptr(),
                value.len() as u32,
            );
        }
    }

    /// Encode and set a value in storage
    pub fn set_encoded<T: Encode>(key: &[u8], value: &T) -> Result<(), Error> {
        let mut buffer = [0u8; MAX_VALUE_SIZE];
        let len = value.encode(&mut buffer)?;
        set(key, &buffer[..len]);
        Ok(())
    }

    /// Delete a value from storage
    pub fn delete(key: &[u8]) {
        unsafe {
            host::host_storage_delete(key.as_ptr(), key.len() as u32);
        }
    }

    /// Check if a key exists in storage
    pub fn has(key: &[u8]) -> bool {
        unsafe { host::host_storage_has(key.as_ptr(), key.len() as u32) != 0 }
    }

    /// The size of a stored value, or `None` when the key does not exist.
    #[cfg(feature = "alloc")]
    pub fn size(key: &[u8]) -> Option<usize> {
        get(key).map(|value| value.len())
    }

    /// One typed value under a fixed key.
    pub struct StorageValue<'a, T> {
        key: &'a [u8],
        kind: core::marker::PhantomData<T>,
    }

    impl<'a, T: Encode + Decode> StorageValue<'a, T> {
        /// The value stored under `key`.
        pub const fn new(key: &'a [u8]) -> Self {
            Self {
                key,
                kind: core::marker::PhantomData,
            }
        }

        /// The value, or `None` when it was never set or does not decode as `T`.
        pub fn get(&self) -> Option<T> {
            get_decoded(self.key)
        }

        /// Set the value.
        pub fn set(&self, value: &T) -> Result<(), Error> {
            set_encoded(self.key, value)
        }

        /// Delete the value.
        pub fn delete(&self) {
            delete(self.key);
        }

        /// Whether a value is stored.
        pub fn exists(&self) -> bool {
            has(self.key)
        }
    }

    /// Storage map helper for key-value mappings
    pub struct StorageMap<'a> {
        prefix: &'a [u8],
    }

    impl<'a> StorageMap<'a> {
        /// Create a new storage map with a prefix
        pub const fn new(prefix: &'a [u8]) -> Self {
            Self { prefix }
        }

        /// Build a storage key from the prefix and a key
        fn build_key(&self, key: &[u8], buffer: &mut [u8]) -> usize {
            let prefix_len = self.prefix.len();
            buffer[..prefix_len].copy_from_slice(self.prefix);
            buffer[prefix_len..prefix_len + key.len()].copy_from_slice(key);
            prefix_len + key.len()
        }

        /// Get a value from the map
        #[cfg(feature = "alloc")]
        pub fn get(&self, key: &[u8]) -> Option<alloc::vec::Vec<u8>> {
            let mut key_buffer = [0u8; 512];
            let key_len = self.build_key(key, &mut key_buffer);
            get(&key_buffer[..key_len])
        }

        /// Get and decode a value from the map
        pub fn get_decoded<T: Decode>(&self, key: &[u8]) -> Option<T> {
            let mut key_buffer = [0u8; 512];
            let key_len = self.build_key(key, &mut key_buffer);
            get_decoded(&key_buffer[..key_len])
        }

        /// Set a value in the map
        pub fn set(&self, key: &[u8], value: &[u8]) {
            let mut key_buffer = [0u8; 512];
            let key_len = self.build_key(key, &mut key_buffer);
            set(&key_buffer[..key_len], value);
        }

        /// Encode and set a value in the map
        pub fn set_encoded<T: Encode>(&self, key: &[u8], value: &T) -> Result<(), Error> {
            let mut key_buffer = [0u8; 512];
            let key_len = self.build_key(key, &mut key_buffer);
            set_encoded(&key_buffer[..key_len], value)
        }

        /// Delete a value from the map
        pub fn delete(&self, key: &[u8]) {
            let mut key_buffer = [0u8; 512];
            let key_len = self.build_key(key, &mut key_buffer);
            delete(&key_buffer[..key_len]);
        }

        /// Check if a key exists in the map
        pub fn has(&self, key: &[u8]) -> bool {
            let mut key_buffer = [0u8; 512];
            let key_len = self.build_key(key, &mut key_buffer);
            has(&key_buffer[..key_len])
        }
    }
}

// =============================================================================
// Environment Module
// =============================================================================

/// Environment and execution context
pub mod env {
    use super::*;

    /// Get the caller's address
    ///
    /// Returns the address of the account that initiated the current call.
    /// For external calls, this is the transaction signer.
    /// For internal calls, this is the calling contract.
    pub fn caller() -> Address {
        let mut buffer = [0u8; 256];
        let len = unsafe { host::host_env_caller(buffer.as_mut_ptr()) };
        Address::from_bytes(&buffer[..len as usize]).unwrap_or_default()
    }

    /// Get this contract's address
    pub fn self_address() -> Address {
        let mut buffer = [0u8; 256];
        let len = unsafe { host::host_env_self_address(buffer.as_mut_ptr()) };
        Address::from_bytes(&buffer[..len as usize]).unwrap_or_default()
    }

    /// Returns true when the current call is executing inside a
    /// governed-intent execution context (i.e. the host invoked us as
    /// part of intent dispatch). When false, `#[governed]` methods
    /// will submit a new intent instead of executing their body.
    ///
    /// The value is host-attested. It is false when no complete intent/plan-step
    /// context exists; `#[governed]` must then submit a child intent rather than
    /// executing its body directly.
    pub fn is_governed_context() -> bool {
        unsafe { host::host_env_is_governed() == 1 }
    }

    /// Get the contract owner's address
    pub fn owner() -> Address {
        let mut buffer = [0u8; 256];
        let len = unsafe { host::host_env_owner(buffer.as_mut_ptr()) };
        Address::from_bytes(&buffer[..len as usize]).unwrap_or_default()
    }

    /// Get the current block height
    pub fn block_height() -> u64 {
        unsafe { host::host_env_block_height() }
    }

    /// Get the current block timestamp (Unix seconds)
    pub fn block_time() -> u64 {
        unsafe { host::host_env_block_time() }
    }

    /// The current block time in nanoseconds since the Unix epoch.
    pub fn block_time_nanos() -> u64 {
        unsafe { host::host_env_block_time_nanos() }
    }

    /// What one gas costs in this call's block at the normal priority, in thousandths of a credit.
    pub fn gas_price() -> u64 {
        unsafe { host::host_env_gas_price() }
    }

    /// The number of the governed act this call runs in: no other act of the node has it, and
    /// later ones have higher ones. 0 in a preview.
    pub fn tx_nonce() -> u64 {
        unsafe { host::host_env_tx_nonce() }
    }

    /// The input of the call the act makes, the same in every contract it reaches: the bytes the
    /// first contract was called with. A private call's is its sealed envelope.
    #[cfg(feature = "alloc")]
    pub fn tx_data() -> alloc::vec::Vec<u8> {
        handed(|out, cap| unsafe { host::host_env_tx_data(out, cap) })
    }

    /// Data of any length the node hands over: read again with twice the room until it fits.
    #[cfg(feature = "alloc")]
    pub(crate) fn handed(read: impl Fn(*mut u8, u32) -> i32) -> alloc::vec::Vec<u8> {
        let mut buffer = alloc::vec![0u8; 1024];
        loop {
            let n = read(buffer.as_mut_ptr(), buffer.len() as u32);
            if n >= 0 {
                buffer.truncate(n as usize);
                return buffer;
            }
            assert!(
                n == Error::BufferTooSmall.result_code(),
                "the node refused the read: {n}"
            );
            let room = buffer.len() * 2;
            buffer.resize(room, 0);
        }
    }

    /// The hash of the block at `height`: one of the 256 before this call's own. `None` for any
    /// other, and for one the node holds no record of.
    pub fn block_hash(height: u64) -> Option<Hash> {
        let mut buffer = [0u8; 32];
        let n = unsafe { host::host_env_block_hash(height, buffer.as_mut_ptr()) };
        (n == 32).then_some(Hash(buffer))
    }

    /// The hash of the block before this call's own, or `None` in the first block.
    pub fn prev_block_hash() -> Option<Hash> {
        let mut buffer = [0u8; 32];
        let n = unsafe { host::host_env_prev_block_hash(buffer.as_mut_ptr()) };
        (n == 32).then_some(Hash(buffer))
    }

    /// 32 bytes that differ for every block, transaction and contract, and are the same every
    /// time this call asks. They are derived from values known before the call runs, so whoever
    /// submits it can work them out first: do not let them decide who wins something of value.
    pub fn random_seed() -> [u8; 32] {
        let mut seed = [0u8; 32];
        let _ = unsafe { host::host_env_random_seed(seed.as_mut_ptr()) };
        seed
    }

    /// The block gas capacity governance had declared when this call's block closed, or `None` while
    /// it has declared none. The node measures its congestion against it; no block is stopped at it.
    pub fn block_gas_limit() -> Option<u64> {
        match unsafe { host::host_env_block_gas_limit() } {
            0 => None,
            capacity => Some(capacity),
        }
    }

    /// The identity that closed this call's block.
    #[cfg(feature = "alloc")]
    pub fn block_proposer() -> Address {
        Address::from_str(&block_text(|out, cap| unsafe {
            host::host_env_block_proposer(out, cap)
        }))
        .unwrap_or_default()
    }

    /// The Accumulate network the node anchors to, such as `Kermit`.
    #[cfg(feature = "alloc")]
    pub fn chain_id() -> alloc::string::String {
        block_text(|out, cap| unsafe { host::host_env_chain_id(out, cap) })
    }

    /// This call's block as JSON: height, time (Unix seconds), hash, prevHash, proposer, chainId,
    /// gasLimit.
    #[cfg(feature = "alloc")]
    pub fn block_info_json() -> alloc::vec::Vec<u8> {
        block_text(|out, cap| unsafe { host::host_env_block_info(out, cap) }).into_bytes()
    }

    /// A text of this call's block, which always fits: a refusal is a fault, never an empty answer.
    #[cfg(feature = "alloc")]
    fn block_text(read: impl Fn(*mut u8, u32) -> i32) -> alloc::string::String {
        let mut buffer = alloc::vec![0u8; MAX_RECORD_SIZE];
        let n = read(buffer.as_mut_ptr(), buffer.len() as u32);
        assert!(n >= 0, "the node refused a read of the block: {n}");
        buffer.truncate(n as usize);
        alloc::string::String::from_utf8(buffer).expect("the node's text is UTF-8")
    }

    /// Get the value (tokens) sent with the call
    pub fn value() -> U256 {
        let mut buffer = [0u8; 32];
        let _ = unsafe { host::host_env_value(buffer.as_mut_ptr()) };
        U256::from_be_bytes(&buffer)
    }

    /// Get the remaining gas
    pub fn gas_remaining() -> u64 {
        unsafe { host::host_env_gas_remaining() }
    }

    /// Get the transaction hash
    pub fn tx_hash() -> Hash {
        let mut buffer = [0u8; 32];
        let _ = unsafe { host::host_env_tx_hash(buffer.as_mut_ptr()) };
        Hash(buffer)
    }

    /// How deep the current call stands: 0 for the called contract, one more per nested call.
    pub fn call_depth() -> u32 {
        unsafe { host::host_env_call_depth() as u32 }
    }

    /// True when this frame may not write.
    pub fn is_read_only() -> bool {
        unsafe { host::host_env_is_read_only() != 0 }
    }

    /// Gas consumed so far.
    pub fn gas_used() -> u64 {
        unsafe { host::host_env_gas_used() }
    }

    /// The gas limit of this execution.
    pub fn gas_limit() -> u64 {
        unsafe { host::host_env_gas_limit() }
    }

    /// The size of the code `address` holds, or `None` for a malformed address. 0 means it holds none.
    /// Needs the account-read capability.
    pub fn code_size(address: &[u8]) -> Option<u64> {
        let size = unsafe { host::host_env_code_size(address.as_ptr(), address.len() as u32) };
        if size < 0 {
            None
        } else {
            Some(size as u64)
        }
    }

    /// The hash of the code `address` holds, or `None` when it holds none or the address is malformed.
    /// Needs the account-read capability.
    pub fn code_hash(address: &[u8]) -> Option<Hash> {
        let mut buffer = [0u8; 32];
        let n = unsafe {
            host::host_env_code_hash(address.as_ptr(), address.len() as u32, buffer.as_mut_ptr())
        };
        if n == 32 {
            Some(Hash(buffer))
        } else {
            None
        }
    }

    /// The call record as JSON: contract, caller, origin, value, callDepth, readOnly.
    #[cfg(feature = "alloc")]
    pub fn call_info_json() -> alloc::vec::Vec<u8> {
        let mut buffer = alloc::vec![0u8; MAX_RECORD_SIZE];
        let len = unsafe { host::host_env_call_info(buffer.as_mut_ptr()) };
        buffer.truncate(len.max(0) as usize);
        buffer
    }

    /// The transaction record as JSON: hash, origin, nonce, gasLimit, value.
    #[cfg(feature = "alloc")]
    pub fn tx_info_json() -> alloc::vec::Vec<u8> {
        let mut buffer = alloc::vec![0u8; MAX_RECORD_SIZE];
        let len = unsafe { host::host_env_tx_info(buffer.as_mut_ptr()) };
        buffer.truncate(len.max(0) as usize);
        buffer
    }

    /// The account that started the transaction, however deep this call stands.
    #[cfg(feature = "alloc")]
    pub fn origin() -> Address {
        origin_in(&tx_info_json())
    }

    #[cfg(feature = "alloc")]
    pub(crate) fn origin_in(tx_info: &[u8]) -> Address {
        core::str::from_utf8(tx_info)
            .ok()
            .and_then(|json| json.split("\"origin\":\"").nth(1))
            .and_then(|rest| rest.split('"').next())
            .and_then(Address::from_str)
            .unwrap_or_default()
    }

    /// The largest environment record the host writes.
    pub const MAX_RECORD_SIZE: usize = 4096;

    /// Get the full execution context
    pub fn context() -> Context {
        Context {
            caller: caller(),
            block_height: block_height(),
            block_time: block_time(),
            tx_hash: tx_hash(),
            value: value(),
            gas_limit: gas_remaining(),
        }
    }

    /// Log a message at the info level. It is read in the contract's log
    /// (`GET /v4/mission/contracts/{contract}/logs`), a call that failed included.
    pub fn log(msg: &str) {
        unsafe {
            host::host_log(msg.as_ptr(), msg.len() as u32);
        }
    }

    /// How serious a message is. A node keeps messages down to the level its operator sets,
    /// `Info` unless told otherwise.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    #[repr(u32)]
    pub enum LogLevel {
        Error = 1,
        Warn = 2,
        Info = 3,
        Debug = 4,
        Trace = 5,
    }

    /// Log a message at `level`. The call pays the same whether or not the node keeps messages at
    /// that level.
    pub fn log_at(level: LogLevel, msg: &str) {
        let _ = unsafe { host::host_log_at(level as u32, msg.as_ptr(), msg.len() as u32) };
    }

    /// End the call for a fault in the contract itself. It is undone as `revert` undoes it, and the
    /// message is also in the contract's log as an error. A Rust `panic!` in a `#[contract_impl]`
    /// contract does the same, naming its file and line.
    pub fn panic(msg: &str) -> ! {
        unsafe { host::host_panic(msg.as_ptr(), msg.len() as u32) }
    }

    /// The panic handler of a contract built without `std`, which names its own: it tells the node
    /// why the contract stopped, and where.
    ///
    /// ```ignore
    /// #[panic_handler]
    /// fn stopped(info: &core::panic::PanicInfo) -> ! {
    ///     infrix_sdk::env::report_panic(info)
    /// }
    /// ```
    pub fn report_panic(info: &core::panic::PanicInfo) -> ! {
        panicked(format_args!("{}", info.message()), info.location())
    }

    pub(crate) fn panicked(said: core::fmt::Arguments, at: Option<&core::panic::Location>) -> ! {
        let line = PanicLine::new(said, at);
        unsafe { host::host_panic(line.text.as_ptr(), line.len as u32) }
    }

    /// Why a contract stopped and where, built without allocating: a contract may stop because it
    /// is out of memory. A long reason is cut short, never its place.
    pub(crate) struct PanicLine {
        text: [u8; 1024],
        len: usize,
        room: usize,
    }

    impl PanicLine {
        pub(crate) fn new(said: core::fmt::Arguments, at: Option<&core::panic::Location>) -> Self {
            use core::fmt::Write;
            let mut line = PanicLine {
                text: [0; 1024],
                len: 0,
                room: 800,
            };
            let _ = line.write_fmt(said);
            line.room = line.text.len();
            if let Some(at) = at {
                let _ = write!(line, " ({}:{}:{})", at.file(), at.line(), at.column());
            }
            line
        }

        #[cfg(test)]
        pub(crate) fn as_bytes(&self) -> &[u8] {
            &self.text[..self.len]
        }
    }

    impl core::fmt::Write for PanicLine {
        fn write_str(&mut self, s: &str) -> core::fmt::Result {
            let mut n = s.len().min(self.room.saturating_sub(self.len));
            while !s.is_char_boundary(n) {
                n -= 1;
            }
            self.text[self.len..self.len + n].copy_from_slice(&s.as_bytes()[..n]);
            self.len += n;
            Ok(())
        }
    }

    /// Revert the transaction with a message
    pub fn revert(msg: &str) -> ! {
        unsafe {
            host::host_revert(msg.as_ptr(), msg.len() as u32);
        }
    }

    /// Assert a condition, reverting if false
    pub fn assert(condition: bool, msg: &str) {
        unsafe {
            host::host_assert(condition as i32, msg.as_ptr(), msg.len() as u32);
        }
    }

    /// Require a condition, returning an error if false
    pub fn require(condition: bool, error: Error) -> Result<(), Error> {
        if condition {
            Ok(())
        } else {
            Err(error)
        }
    }
}

// =============================================================================
// L0 Module (Accumulate Layer 0 Operations)
// =============================================================================

/// Accumulate L0 (Layer 0) operations
pub mod l0 {
    use super::*;

    /// A key page's signers and thresholds as JSON: `signers` (each
    /// `publicKeyHash`, `delegate`, `lastUsedOn`), `acceptThreshold`,
    /// `rejectThreshold`, `responseThreshold`. Needs `account:read` and the
    /// page in `token_account_scopes`.
    #[cfg(feature = "alloc")]
    pub fn key_page_signers_json(page: &Address) -> Result<alloc::vec::Vec<u8>, Error> {
        let url_bytes = page.as_bytes();
        let mut buffer = alloc::vec![0u8; 65536];
        let len = unsafe {
            host::host_authority_signers(
                url_bytes.as_ptr(),
                url_bytes.len() as u32,
                buffer.as_mut_ptr(),
                buffer.len() as u32,
            )
        };
        record_result(len, buffer)
    }

    /// Whether this contract is an authority of the account. Needs
    /// `account:read`.
    pub fn contract_is_authority(url: &Address) -> Result<bool, Error> {
        let url_bytes = url.as_bytes();
        let answer =
            unsafe { host::host_authority_is_contract(url_bytes.as_ptr(), url_bytes.len() as u32) };
        if answer < 0 {
            return Err(Error::from_result_code(answer).unwrap_or(Error::Unknown));
        }
        Ok(answer == 1)
    }

    /// A data account's entries from index `start`, at most `count` (and at
    /// most 100), as JSON: `start` and `entries`, each a list of hex data
    /// parts. Needs `data:read`.
    #[cfg(feature = "alloc")]
    pub fn data_range_json(
        url: &Address,
        start: u64,
        count: u64,
    ) -> Result<alloc::vec::Vec<u8>, Error> {
        let url_bytes = url.as_bytes();
        let mut buffer = alloc::vec![0u8; 65536];
        let len = unsafe {
            host::host_l0_get_data_range(
                url_bytes.as_ptr(),
                url_bytes.len() as u32,
                start,
                count,
                buffer.as_mut_ptr(),
                buffer.len() as u32,
            )
        };
        record_result(len, buffer)
    }

    /// The written length as the record, or the refusal the host named.
    #[cfg(feature = "alloc")]
    fn record_result(
        len: i32,
        mut buffer: alloc::vec::Vec<u8>,
    ) -> Result<alloc::vec::Vec<u8>, Error> {
        if len < 0 {
            return Err(Error::from_result_code(len).unwrap_or(Error::Unknown));
        }
        buffer.truncate(len as usize);
        Ok(buffer)
    }

    /// The account at `url` as the network holds it, decoded by its type, as
    /// JSON: `type` and `url`, then that type's fields (a key page's `keys` and
    /// thresholds, a token account's `tokenUrl` and `balance`, ...).
    ///
    /// Needs `account:read`, and a `token_account_scopes` entry for any account
    /// but the contract's own. `Err(Error::AccountNotFound)` when the network
    /// holds no such account.
    #[cfg(feature = "alloc")]
    pub fn account_record_json(url: &Address) -> Result<alloc::vec::Vec<u8>, Error> {
        let url_bytes = url.as_bytes();
        let mut buffer = alloc::vec![0u8; 65536];
        let len = unsafe {
            host::host_account_record(
                url_bytes.as_ptr(),
                url_bytes.len() as u32,
                buffer.as_mut_ptr(),
                buffer.len() as u32,
            )
        };
        record_result(len, buffer)
    }

    /// Account types for L0 accounts
    #[repr(u8)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum AccountType {
        /// ADI (Accumulate Digital Identifier)
        ADI = 0,
        /// Token Account
        TokenAccount = 1,
        /// Lite Token Account
        LiteTokenAccount = 2,
        /// Data Account
        DataAccount = 3,
        /// Key Book
        KeyBook = 4,
        /// Key Page
        KeyPage = 5,
    }

    /// L0 Account information
    #[derive(Clone, Debug)]
    pub struct L0Account {
        pub url: Address,
        pub account_type: AccountType,
        pub balance: U256,
        pub credit_balance: u64,
        pub data_entry_count: u64,
    }

    /// Get information about an L0 account
    pub fn get_account(url: &Address) -> Option<L0Account> {
        let url_bytes = url.as_bytes();
        let mut buffer = [0u8; 1024];

        let result = unsafe {
            host::host_l0_get_account(
                url_bytes.as_ptr(),
                url_bytes.len() as u32,
                buffer.as_mut_ptr(),
            )
        };

        if result < 0 {
            return None;
        }

        // Decode account info
        let account_type = match buffer[0] {
            0 => AccountType::ADI,
            1 => AccountType::TokenAccount,
            2 => AccountType::LiteTokenAccount,
            3 => AccountType::DataAccount,
            4 => AccountType::KeyBook,
            5 => AccountType::KeyPage,
            _ => return None,
        };

        let balance = U256::from_be_bytes(buffer[1..33].try_into().unwrap_or(&[0u8; 32]));
        let credit_balance = u64::from_be_bytes([
            buffer[33], buffer[34], buffer[35], buffer[36], buffer[37], buffer[38], buffer[39],
            buffer[40],
        ]);
        let data_entry_count = u64::from_be_bytes([
            buffer[41], buffer[42], buffer[43], buffer[44], buffer[45], buffer[46], buffer[47],
            buffer[48],
        ]);

        Some(L0Account {
            url: url.clone(),
            account_type,
            balance,
            credit_balance,
            data_entry_count,
        })
    }

    /// Get the token balance of an L0 account
    pub fn get_balance(url: &Address) -> U256 {
        let url_bytes = url.as_bytes();
        let mut buffer = [0u8; 32];

        let result = unsafe {
            host::host_l0_get_balance(
                url_bytes.as_ptr(),
                url_bytes.len() as u32,
                buffer.as_mut_ptr(),
            )
        };

        if result < 0 {
            U256::ZERO
        } else {
            U256::from_be_bytes(&buffer)
        }
    }

    /// Get data from an L0 Data Account
    #[cfg(feature = "alloc")]
    pub fn get_data(url: &Address, entry_hash: &Hash) -> Option<alloc::vec::Vec<u8>> {
        let url_bytes = url.as_bytes();
        let mut buffer = alloc::vec![0u8; 65536];

        let result = unsafe {
            host::host_l0_get_data(
                url_bytes.as_ptr(),
                url_bytes.len() as u32,
                entry_hash.0.as_ptr(),
                buffer.as_mut_ptr(),
            )
        };

        if result < 0 {
            None
        } else {
            buffer.truncate(result as usize);
            Some(buffer)
        }
    }

    /// Get data from an L0 Data Account into a buffer
    pub fn get_data_into(url: &Address, entry_hash: &Hash, buffer: &mut [u8]) -> Option<usize> {
        let url_bytes = url.as_bytes();

        let result = unsafe {
            host::host_l0_get_data(
                url_bytes.as_ptr(),
                url_bytes.len() as u32,
                entry_hash.0.as_ptr(),
                buffer.as_mut_ptr(),
            )
        };

        if result < 0 {
            None
        } else {
            Some(result as usize)
        }
    }

    /// Create an L0 account.
    ///
    /// Served by the node's ONE governed L0 write path (infrix-core matrix row
    /// C.EXECUTOR.L0WRITE.SERVED, proven on Kermit 2026-09-03). The write is
    /// performed only when ALL of the following hold, and answers an error
    /// otherwise:
    ///
    /// * the call runs inside a governed `CONTRACT_CALL` intent's plan step;
    /// * the intent's spine-verified actor governs the parent identity on chain;
    /// * this contract DECLARED `account:create` in its `infrix:manifest`
    ///   custom section (a JSON `ContractManifest`; a module importing this
    ///   function without the declaration is refused at deploy);
    /// * only a DATA account (`AccountType::Data`) can be created this way;
    /// * the step's gas budget (`customParams.gasLimit`, default 5000) covers
    ///   the 10000-gas charge of a network write.
    ///
    /// The node signs with its configured L0 signer, draws its timestamp from a
    /// durable nonce store, waits for delivery, and records the network's
    /// transaction id on the execution recording.
    pub fn create_account(url: &Address, account_type: AccountType) -> Result<(), Error> {
        let url_bytes = url.as_bytes();

        let result = unsafe {
            host::host_l0_create_account(
                url_bytes.as_ptr(),
                url_bytes.len() as u32,
                account_type as u8,
            )
        };

        if result < 0 {
            Err(Error::from_code((-result) as u32))
        } else {
            Ok(())
        }
    }

    /// Write data to an L0 Data Account.
    ///
    /// Served by the node's ONE governed L0 write path (infrix-core matrix row
    /// C.EXECUTOR.L0WRITE.SERVED, proven on Kermit 2026-09-03): the write lands
    /// only inside a governed `CONTRACT_CALL` intent, only when the intent's
    /// spine-verified actor governs `url` on chain, only when this contract
    /// declared `data:write` in its `infrix:manifest` custom section, and only
    /// when the step's gas budget (`customParams.gasLimit`) covers the
    /// 10000-gas charge. The node signs with its configured L0 signer, waits
    /// for delivery, and records the network transaction id as evidence.
    /// Any other condition is an error — never a fabricated success.
    ///
    /// Returns the entry hash computed from `data` on success.
    pub fn write_data(url: &Address, data: &[u8]) -> Result<Hash, Error> {
        let url_bytes = url.as_bytes();

        let result = unsafe {
            host::host_l0_write_data(
                url_bytes.as_ptr(),
                url_bytes.len() as u32,
                data.as_ptr(),
                data.len() as u32,
            )
        };

        if result < 0 {
            Err(Error::from_code((-result) as u32))
        } else {
            // Compute entry hash (SHA-256 of data)
            Ok(super::crypto::sha256(data))
        }
    }

    /// Transfer tokens between L0 accounts.
    ///
    /// Served by the node's ONE governed L0 write path (infrix-core matrix row
    /// C.EXECUTOR.L0WRITE.SERVED): only inside a governed `CONTRACT_CALL`
    /// intent, only when the intent's spine-verified actor governs `from` on
    /// chain, only when this contract declared `token:transfer` in its
    /// `infrix:manifest` custom section, and only within the step's gas
    /// budget (`customParams.gasLimit`). `amount` is in the token's smallest
    /// unit. Anything else is an error.
    pub fn transfer(from: &Address, to: &Address, amount: &U256) -> Result<(), Error> {
        let from_bytes = from.as_bytes();
        let to_bytes = to.as_bytes();
        let amount_bytes = amount.to_be_bytes();

        let result = unsafe {
            host::host_l0_transfer(
                from_bytes.as_ptr(),
                from_bytes.len() as u32,
                to_bytes.as_ptr(),
                to_bytes.len() as u32,
                amount_bytes.as_ptr(),
            )
        };

        if result < 0 {
            Err(Error::from_code((-result) as u32))
        } else {
            Ok(())
        }
    }

    /// Burn credits from an L0 key page.
    ///
    /// Served by the node's ONE governed L0 write path (infrix-core matrix row
    /// C.EXECUTOR.L0WRITE.SERVED): only inside a governed `CONTRACT_CALL`
    /// intent, only when the intent's spine-verified actor governs `url` on
    /// chain, only when this contract declared `token:burn` in its
    /// `infrix:manifest` custom section, and only within the step's gas
    /// budget. Credits are used to pay for L0 operations.
    pub fn burn_credits(url: &Address, amount: u64) -> Result<(), Error> {
        let url_bytes = url.as_bytes();

        let result = unsafe {
            host::host_l0_burn_credits(url_bytes.as_ptr(), url_bytes.len() as u32, amount)
        };

        if result < 0 {
            Err(Error::from_code((-result) as u32))
        } else {
            Ok(())
        }
    }

    // The queued writes. Each checks its arguments, this contract's authority and
    // the price, and QUEUES the write: nothing is written while the contract runs.
    // Once the whole call has succeeded, each becomes a child intent of this
    // contract's own, which the governed spine admits, approves and sends to the
    // network. A call that fails or reverts sends none. `Ok` therefore means
    // "queued", never "written". An account that is changed or written from must be
    // governed by this contract's own identity, and the manifest must declare
    // `intent:submit` and the capability each function names.

    fn queued(code: i32) -> Result<(), Error> {
        if code < 0 {
            Err(Error::from_result_code(code).unwrap_or(Error::Unknown))
        } else {
            Ok(())
        }
    }

    /// One block holding each item as its little-endian u32 length and its bytes.
    #[cfg(feature = "alloc")]
    fn list<'a>(items: impl Iterator<Item = &'a [u8]>) -> alloc::vec::Vec<u8> {
        let mut out = alloc::vec::Vec::new();
        for item in items {
            out.extend_from_slice(&(item.len() as u32).to_le_bytes());
            out.extend_from_slice(item);
        }
        out
    }

    /// Queue one entry of several parts for a data account (`data:write`), with
    /// an optional memo (`""` for none). `scratch` writes a scratch entry.
    #[cfg(feature = "alloc")]
    pub fn queue_data(
        url: &Address,
        parts: &[&[u8]],
        memo: &str,
        scratch: bool,
    ) -> Result<(), Error> {
        let block = list(parts.iter().copied());
        queued(unsafe {
            host::host_data_write(
                url.as_bytes().as_ptr(),
                url.as_bytes().len() as u32,
                block.as_ptr(),
                block.len() as u32,
                memo.as_ptr(),
                memo.len() as u32,
                scratch as u32,
            )
        })
    }

    /// Queue one entry written by `from`, a data account of this contract's, to
    /// the lite data account `to` (`data:write`).
    #[cfg(feature = "alloc")]
    pub fn queue_data_to(from: &Address, to: &Address, parts: &[&[u8]]) -> Result<(), Error> {
        let block = list(parts.iter().copied());
        queued(unsafe {
            host::host_data_write_to(
                from.as_bytes().as_ptr(),
                from.as_bytes().len() as u32,
                to.as_bytes().as_ptr(),
                to.as_bytes().len() as u32,
                block.as_ptr(),
                block.len() as u32,
            )
        })
    }

    /// Queue the first entry of a new lite data account (`data:write`), and
    /// answer the address it will have. The entry needs at least two parts.
    #[cfg(feature = "alloc")]
    pub fn queue_lite_data_account(parts: &[&[u8]]) -> Result<Address, Error> {
        let block = list(parts.iter().copied());
        let mut out = [0u8; 70];
        let len = unsafe {
            host::host_data_create_lite(
                block.as_ptr(),
                block.len() as u32,
                out.as_mut_ptr(),
                out.len() as u32,
            )
        };
        queued(len)?;
        Address::from_bytes(&out[..len as usize]).ok_or(Error::EncodingError)
    }

    /// Queue the creation of an account for `token` (`account:create`).
    #[cfg(feature = "alloc")]
    pub fn queue_token_account(
        url: &Address,
        token: &Address,
        authorities: &[Address],
    ) -> Result<(), Error> {
        let block = list(authorities.iter().map(|a| a.as_bytes()));
        queued(unsafe {
            host::host_account_create_token(
                url.as_bytes().as_ptr(),
                url.as_bytes().len() as u32,
                token.as_bytes().as_ptr(),
                token.as_bytes().len() as u32,
                block.as_ptr(),
                block.len() as u32,
            )
        })
    }

    /// Queue the creation of a data account (`account:create`).
    #[cfg(feature = "alloc")]
    pub fn queue_data_account(url: &Address, authorities: &[Address]) -> Result<(), Error> {
        let block = list(authorities.iter().map(|a| a.as_bytes()));
        queued(unsafe {
            host::host_account_create_data(
                url.as_bytes().as_ptr(),
                url.as_bytes().len() as u32,
                block.as_ptr(),
                block.len() as u32,
            )
        })
    }

    /// Queue adding an authority to an account (`authority:modify`).
    pub fn queue_add_authority(url: &Address, authority: &Address) -> Result<(), Error> {
        queued(unsafe {
            host::host_authority_add(
                url.as_bytes().as_ptr(),
                url.as_bytes().len() as u32,
                authority.as_bytes().as_ptr(),
                authority.as_bytes().len() as u32,
            )
        })
    }

    /// Queue removing an authority from an account (`authority:modify`).
    pub fn queue_remove_authority(url: &Address, authority: &Address) -> Result<(), Error> {
        queued(unsafe {
            host::host_authority_remove(
                url.as_bytes().as_ptr(),
                url.as_bytes().len() as u32,
                authority.as_bytes().as_ptr(),
                authority.as_bytes().len() as u32,
            )
        })
    }

    /// Queue adding a key to a key page by its hash, with the book that may also
    /// sign for it (`authority:modify`).
    pub fn queue_add_key(
        page: &Address,
        key_hash: &Hash,
        delegate: Option<&Address>,
    ) -> Result<(), Error> {
        let delegate = delegate.map_or(&[][..], |d| d.as_bytes());
        queued(unsafe {
            host::host_key_page_add_key(
                page.as_bytes().as_ptr(),
                page.as_bytes().len() as u32,
                key_hash.0.as_ptr(),
                delegate.as_ptr(),
                delegate.len() as u32,
            )
        })
    }

    /// Queue setting the delegate of a key's entry; `None` clears it
    /// (`authority:modify`).
    pub fn queue_set_key_delegate(
        page: &Address,
        key_hash: &Hash,
        delegate: Option<&Address>,
    ) -> Result<(), Error> {
        let delegate = delegate.map_or(&[][..], |d| d.as_bytes());
        queued(unsafe {
            host::host_key_page_set_delegate(
                page.as_bytes().as_ptr(),
                page.as_bytes().len() as u32,
                key_hash.0.as_ptr(),
                delegate.as_ptr(),
                delegate.len() as u32,
            )
        })
    }

    /// Queue removing a key from a key page (`authority:modify`).
    pub fn queue_remove_key(page: &Address, key_hash: &Hash) -> Result<(), Error> {
        queued(unsafe {
            host::host_key_page_remove_key(
                page.as_bytes().as_ptr(),
                page.as_bytes().len() as u32,
                key_hash.0.as_ptr(),
            )
        })
    }

    /// Queue setting a key page's thresholds (`authority:modify`). A zero leaves
    /// that threshold as it is; all three zero is refused. Each one set is its own
    /// child intent.
    pub fn queue_page_thresholds(
        page: &Address,
        accept: u64,
        reject: u64,
        response: u64,
    ) -> Result<(), Error> {
        queued(unsafe {
            host::host_key_page_set_thresholds(
                page.as_bytes().as_ptr(),
                page.as_bytes().len() as u32,
                accept,
                reject,
                response,
            )
        })
    }

    // The ledger acts. Each submits a CHILD INTENT of this contract's own and answers
    // that intent's id: the network is written when the intent has run its plan. The
    // manifest must declare `intent:submit` and the capability each function names.

    #[cfg(feature = "alloc")]
    fn ledger_act(action: &str, params: &[(&str, &str)]) -> Result<alloc::string::String, Error> {
        use crate::governance::push_json_string;
        let mut out = alloc::vec::Vec::new();
        out.extend_from_slice(b"{\"subsystem\":\"l0\",\"action\":");
        push_json_string(&mut out, action);
        out.extend_from_slice(b",\"params\":{");
        for (i, (key, value)) in params.iter().enumerate() {
            if i > 0 {
                out.push(b',');
            }
            push_json_string(&mut out, key);
            out.push(b':');
            push_json_string(&mut out, value);
        }
        out.extend_from_slice(b"}}");
        crate::governance::submit_intent("SUBSYSTEM_ACTION", &out)
    }

    #[cfg(feature = "alloc")]
    fn text(url: &Address) -> Result<&str, Error> {
        core::str::from_utf8(url.as_bytes()).map_err(|_| Error::InvalidArgument)
    }

    /// `amount` in decimal digits, as the node reads it.
    #[cfg(feature = "alloc")]
    fn decimal(amount: &U256) -> alloc::string::String {
        let mut rest = amount.to_be_bytes();
        let mut digits = alloc::vec::Vec::new();
        while digits.is_empty() || rest.iter().any(|b| *b != 0) {
            let mut carry = 0u32;
            for b in rest.iter_mut() {
                let n = carry * 256 + *b as u32;
                *b = (n / 10) as u8;
                carry = n % 10;
            }
            digits.push(b'0' + carry as u8);
        }
        digits.iter().rev().map(|d| *d as char).collect()
    }

    /// Issue `amount` of the token `issuer` to the token account `to` (`token:mint`).
    #[cfg(feature = "alloc")]
    pub fn mint(
        issuer: &Address,
        to: &Address,
        amount: &U256,
    ) -> Result<alloc::string::String, Error> {
        let amount = decimal(amount);
        ledger_act(
            "issue_tokens",
            &[
                ("issuer", text(issuer)?),
                ("recipient", text(to)?),
                ("amount", &amount),
            ],
        )
    }

    /// Burn `amount` from the token account `account` (`token:burn`).
    #[cfg(feature = "alloc")]
    pub fn burn(account: &Address, amount: &U256) -> Result<alloc::string::String, Error> {
        let amount = decimal(amount);
        ledger_act("burn_tokens", &[("account", text(account)?), ("amount", &amount)])
    }

    /// Buy `credits` for the key page `page`, paid from the ACME account `from`
    /// (`credits:add`).
    #[cfg(feature = "alloc")]
    pub fn add_credits(
        from: &Address,
        page: &Address,
        credits: u64,
    ) -> Result<alloc::string::String, Error> {
        let credits = decimal(&U256::from(credits));
        ledger_act(
            "add_credits",
            &[("from", text(from)?), ("to", text(page)?), ("credits", &credits)],
        )
    }

    /// The credits a key page or lite identity holds; 0 when there is no such account.
    pub fn get_credits(url: &Address) -> u64 {
        get_account(url).map_or(0, |account| account.credit_balance)
    }

    /// The key books a key page delegates to. Needs what [`key_page_signers_json`] needs.
    #[cfg(feature = "alloc")]
    pub fn get_delegates(page: &Address) -> Result<alloc::vec::Vec<Address>, Error> {
        delegates_in(&key_page_signers_json(page)?)
    }

    #[cfg(feature = "alloc")]
    pub(crate) fn delegates_in(signers_json: &[u8]) -> Result<alloc::vec::Vec<Address>, Error> {
        let json = core::str::from_utf8(signers_json).map_err(|_| Error::DecodingError)?;
        let mut out = alloc::vec::Vec::new();
        for part in json.split("\"delegate\":\"").skip(1) {
            let url = part.split('"').next().unwrap_or("");
            if !url.is_empty() {
                out.push(Address::from_bytes(url.as_bytes()).ok_or(Error::DecodingError)?);
            }
        }
        Ok(out)
    }

    /// Queue `data` as one more entry of a data account (`data:write`).
    #[cfg(feature = "alloc")]
    pub fn append_data(url: &Address, data: &[u8]) -> Result<(), Error> {
        queue_data(url, &[data], "", false)
    }

    /// Authority information for an L0 account
    #[derive(Clone, Debug)]
    pub struct Authority {
        pub key_book: Address,
        pub threshold: u64,
        pub signers: u64,
    }

    /// Get authority information for an L0 account
    pub fn get_authority(url: &Address) -> Option<Authority> {
        let url_bytes = url.as_bytes();
        let mut buffer = [0u8; 512];

        let result = unsafe {
            host::host_l0_get_authority(
                url_bytes.as_ptr(),
                url_bytes.len() as u32,
                buffer.as_mut_ptr(),
            )
        };

        if result < 0 {
            return None;
        }

        let key_book_len = buffer[0] as usize;
        let key_book = Address::from_bytes(&buffer[1..1 + key_book_len])?;

        let offset = 1 + key_book_len;
        let threshold = u64::from_be_bytes([
            buffer[offset],
            buffer[offset + 1],
            buffer[offset + 2],
            buffer[offset + 3],
            buffer[offset + 4],
            buffer[offset + 5],
            buffer[offset + 6],
            buffer[offset + 7],
        ]);
        let signers = u64::from_be_bytes([
            buffer[offset + 8],
            buffer[offset + 9],
            buffer[offset + 10],
            buffer[offset + 11],
            buffer[offset + 12],
            buffer[offset + 13],
            buffer[offset + 14],
            buffer[offset + 15],
        ]);

        Some(Authority {
            key_book,
            threshold,
            signers,
        })
    }

    /// Check whether `signer` holds authority over the L0 account at `url`.
    ///
    /// Authority is granted on proof of a key, not on knowledge of a public
    /// value: the host answers `true` only when `signer` names the identity
    /// (or a key page / key hash of the identity) whose signature the Infrix
    /// spine verified for the governed intent that led to this contract call,
    /// AND a key page of that identity governs `url` on chain. Naming any
    /// other identity's page or key — even one that genuinely governs the
    /// account — yields `false`, as does an execution with no verified actor.
    /// (infrix-core matrix row C.HOSTBRIDGE.AUTHORITY.VERIFIED, 2026-09-03.)
    pub fn check_authority(url: &Address, signer: &Address) -> bool {
        let url_bytes = url.as_bytes();
        let signer_bytes = signer.as_bytes();

        let result = unsafe {
            host::host_l0_check_authority(
                url_bytes.as_ptr(),
                url_bytes.len() as u32,
                signer_bytes.as_ptr(),
                signer_bytes.len() as u32,
            )
        };

        result == 1
    }
}

// =============================================================================
// Events Module
// =============================================================================

/// Event emission for contract logging
pub mod events {
    use super::*;

    /// Emit an event with topics and data
    ///
    /// Topics are indexed for efficient filtering.
    /// Data is the unindexed event payload.
    pub fn emit(topics: &[Topic], data: &[u8]) {
        // Serialize topics
        let mut topic_buffer = [0u8; 128]; // 4 topics * 32 bytes
        let topic_len = topics.len().min(4) * 32;

        for (i, topic) in topics.iter().take(4).enumerate() {
            topic_buffer[i * 32..(i + 1) * 32].copy_from_slice(&topic.0);
        }

        unsafe {
            host::host_event_emit(
                topic_buffer.as_ptr(),
                topic_len as u32,
                data.as_ptr(),
                data.len() as u32,
            );
        }
    }

    /// Emit a simple event with just a topic signature
    pub fn emit_simple(signature: u32) {
        let topic = Topic::from_u32(signature);
        emit(&[topic], &[]);
    }

    /// Emit an event with one indexed value
    pub fn emit_indexed1(signature: u32, indexed: &[u8; 32], data: &[u8]) {
        let topics = [Topic::from_u32(signature), Topic(*indexed)];
        emit(&topics, data);
    }

    /// Emit an event with two indexed values
    pub fn emit_indexed2(signature: u32, indexed1: &[u8; 32], indexed2: &[u8; 32], data: &[u8]) {
        let topics = [
            Topic::from_u32(signature),
            Topic(*indexed1),
            Topic(*indexed2),
        ];
        emit(&topics, data);
    }

    /// Emit an event with three indexed values (maximum)
    pub fn emit_indexed3(
        signature: u32,
        indexed1: &[u8; 32],
        indexed2: &[u8; 32],
        indexed3: &[u8; 32],
        data: &[u8],
    ) {
        let topics = [
            Topic::from_u32(signature),
            Topic(*indexed1),
            Topic(*indexed2),
            Topic(*indexed3),
        ];
        emit(&topics, data);
    }

    /// Emit a raw event under a bytes-named topic with a list of data
    /// segments. Concatenates the segments into a single contiguous
    /// payload, then emits with a sha256-derived topic.
    ///
    /// Used by the `#[evidenced]` proc-macro expansion.
    pub fn emit_raw(topic_name: &[u8], data_parts: &[&[u8]]) {
        let topic_hash = crate::crypto::sha256(topic_name);
        let topic = Topic(topic_hash.0);
        let mut total = 0usize;
        for p in data_parts {
            total += p.len();
        }
        let mut payload = alloc::vec::Vec::with_capacity(total);
        for p in data_parts {
            payload.extend_from_slice(p);
        }
        emit(&[topic], &payload);
    }
}

// =============================================================================
// Crypto Module
// =============================================================================

/// Cryptographic operations
pub mod crypto {
    use super::*;

    /// Verify the proof a JSON request describes. Its `system` is groth16,
    /// groth16-batch, plonk, bbs-signature, bbs-proof, vc or vp. A request the node
    /// cannot read is false. Needs the `"crypto:verify"` capability.
    pub fn zkp_verify(request_json: &[u8]) -> bool {
        let mut output = [0u8; 1];
        let ran = unsafe {
            host::host_zkp_verify(
                request_json.as_ptr(),
                request_json.len() as u32,
                output.as_mut_ptr(),
            )
        };
        ran == 1 && output[0] == 1
    }

    /// What a verified BBS+ proof discloses of the document its holder was given.
    #[cfg(feature = "alloc")]
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct Disclosure {
        /// Each disclosed message with its place in the signed document, in the document's order.
        pub messages: alloc::vec::Vec<(u32, [u8; 32])>,
        /// How many messages of the document the holder kept back.
        pub hidden: u32,
    }

    #[cfg(feature = "alloc")]
    impl Disclosure {
        /// The message at `index` of the signed document, or `None` when the holder kept it back.
        pub fn message(&self, index: u32) -> Option<&[u8; 32]> {
            let found = self.messages.iter().find(|(at, _)| *at == index);
            found.map(|(_, message)| message)
        }

        pub(crate) fn read(answer: &[u8]) -> Option<Self> {
            let number = |b: &[u8]| Some(u32::from_le_bytes(b.try_into().ok()?));
            let entries = answer.get(4..)?.chunks_exact(36);
            if !entries.remainder().is_empty() {
                return None;
            }
            Some(Self {
                hidden: number(&answer[..4])?,
                messages: entries
                    .map(|e| Some((number(&e[..4])?, e[4..].try_into().ok()?)))
                    .collect::<Option<_>>()?,
            })
        }
    }

    /// Verify the BBS+ proof of a `bbs-proof` request (`zkp_verify`) and say which messages of the
    /// signed document it discloses. A proof is spent once: ask this or `zkp_verify`, not both.
    /// `InvalidArgument` is a request the node cannot read, `InvalidSignature` a proof that does not
    /// verify. Needs the `"crypto:verify"` capability.
    #[cfg(feature = "alloc")]
    pub fn disclosed_messages(request_json: &[u8]) -> Result<Disclosure, Error> {
        let mut buffer = alloc::vec![0u8; 1024];
        loop {
            let n = unsafe {
                host::host_zkp_disclosed_messages(
                    request_json.as_ptr(),
                    request_json.len() as u32,
                    buffer.as_mut_ptr(),
                    buffer.len() as u32,
                )
            };
            if n >= 0 {
                return Disclosure::read(&buffer[..n as usize]).ok_or(Error::DecodingError);
            }
            if n != Error::BufferTooSmall.result_code() {
                return Err(Error::from_code(n.unsigned_abs()));
            }
            let room = buffer.len() * 2; // an answer that does not fit spends nothing
            buffer.resize(room, 0);
        }
    }

    /// Compute SHA-256 hash
    pub fn sha256(data: &[u8]) -> Hash {
        let mut output = [0u8; 32];
        unsafe {
            host::host_crypto_sha256(data.as_ptr(), data.len() as u32, output.as_mut_ptr());
        }
        Hash(output)
    }

    /// Compute SHA3-256 hash
    pub fn sha3_256(data: &[u8]) -> Hash {
        let mut output = [0u8; 32];
        unsafe {
            host::host_crypto_sha3_256(data.as_ptr(), data.len() as u32, output.as_mut_ptr());
        }
        Hash(output)
    }

    /// Compute Keccak-256 hash (Ethereum compatible)
    pub fn keccak256(data: &[u8]) -> Hash {
        let mut output = [0u8; 32];
        unsafe {
            host::host_crypto_keccak256(data.as_ptr(), data.len() as u32, output.as_mut_ptr());
        }
        Hash(output)
    }

    /// Compute Blake2b-256 hash
    pub fn blake2b_256(data: &[u8]) -> Hash {
        let mut output = [0u8; 32];
        unsafe {
            host::host_crypto_blake2b_256(data.as_ptr(), data.len() as u32, output.as_mut_ptr());
        }
        Hash(output)
    }

    /// Compute RIPEMD-160 hash (returns 20 bytes)
    pub fn ripemd160(data: &[u8]) -> [u8; 20] {
        let mut output = [0u8; 20];
        unsafe {
            host::host_crypto_ripemd160(data.as_ptr(), data.len() as u32, output.as_mut_ptr());
        }
        output
    }

    /// Verify an Ed25519 signature
    pub fn ed25519_verify(message: &[u8], signature: &[u8; 64], public_key: &[u8; 32]) -> bool {
        let result = unsafe {
            host::host_crypto_ed25519_verify(
                message.as_ptr(),
                message.len() as u32,
                signature.as_ptr(),
                public_key.as_ptr(),
            )
        };
        result == 1
    }

    /// Verify a secp256k1 ECDSA signature (r || s) over the SHA-256 of
    /// `message`. The host hashes the message: pass the message, not its digest.
    pub fn secp256k1_verify(message: &[u8], signature: &[u8; 64], public_key: &[u8; 33]) -> bool {
        let result = unsafe {
            host::host_crypto_secp256k1_verify(
                message.as_ptr(),
                message.len() as u32,
                signature.as_ptr(),
                public_key.as_ptr(),
            )
        };
        result == 1
    }

    /// Recover the uncompressed secp256k1 public key (0x04 || x || y) that made a
    /// signature over a 32-byte digest. `None` when no key made it, or `message`
    /// is not 32 bytes.
    pub fn secp256k1_recover(
        message: &[u8],
        signature: &[u8; 64],
        recovery_id: u8,
    ) -> Option<[u8; 65]> {
        let mut output = [0u8; 65];
        let result = unsafe {
            host::host_crypto_secp256k1_recover(
                message.as_ptr(),
                message.len() as u32,
                signature.as_ptr(),
                recovery_id,
                output.as_mut_ptr(),
            )
        };

        if result < 0 {
            None
        } else {
            Some(output)
        }
    }

    /// Verify a BLS12-381 signature: the basic scheme of
    /// draft-irtf-cfrg-bls-signature with G1 public keys, tag
    /// `BLS_SIG_BLS12381G2_XMD:SHA-256_SSWU_RO_NUL_`. The native test host answers
    /// `false` for every signature.
    pub fn bls12_381_verify(message: &[u8], signature: &[u8; 96], public_key: &[u8; 48]) -> bool {
        let result = unsafe {
            host::host_crypto_bls12_381_verify(
                message.as_ptr(),
                message.len() as u32,
                signature.as_ptr(),
                public_key.as_ptr(),
            )
        };
        result == 1
    }

    /// One piece of contract memory a multi-segment host function reads in place.
    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct Segment {
        pub(crate) ptr: *const u8,
        pub(crate) len: u32,
    }

    fn segments<const N: usize>(parts: &[&[u8]; N]) -> [Segment; N] {
        parts.map(|p| Segment {
            ptr: p.as_ptr(),
            len: p.len() as u32,
        })
    }

    /// Compute SHA-512 hash
    pub fn sha512(data: &[u8]) -> [u8; 64] {
        let mut output = [0u8; 64];
        unsafe {
            host::host_crypto_sha512(data.as_ptr(), data.len() as u32, output.as_mut_ptr());
        }
        output
    }

    /// Compute SHA3-512 hash
    pub fn sha3_512(data: &[u8]) -> [u8; 64] {
        let mut output = [0u8; 64];
        unsafe {
            host::host_crypto_sha3_512(data.as_ptr(), data.len() as u32, output.as_mut_ptr());
        }
        output
    }

    /// Compute Blake2b-512 hash
    pub fn blake2b_512(data: &[u8]) -> [u8; 64] {
        let mut output = [0u8; 64];
        unsafe {
            host::host_crypto_blake2b_512(data.as_ptr(), data.len() as u32, output.as_mut_ptr());
        }
        output
    }

    /// SHA-256 of the parts one after another, without copying them together
    /// (up to 1024 parts). Where a part's length can vary, hash the length too:
    /// `["ab", "c"]` and `["a", "bc"]` are the same bytes.
    pub fn sha256_multi<const N: usize>(parts: &[&[u8]; N]) -> Hash {
        let (table, mut output) = (segments(parts), [0u8; 32]);
        unsafe {
            host::host_crypto_sha256_multi(table.as_ptr(), N as u32, output.as_mut_ptr());
        }
        Hash(output)
    }

    /// Keccak-256 of the parts one after another (see [`sha256_multi`]).
    pub fn keccak256_multi<const N: usize>(parts: &[&[u8]; N]) -> Hash {
        let (table, mut output) = (segments(parts), [0u8; 32]);
        unsafe {
            host::host_crypto_keccak256_multi(table.as_ptr(), N as u32, output.as_mut_ptr());
        }
        Hash(output)
    }

    /// HMAC-SHA256 (RFC 2104). A contract's code, state and arguments are
    /// readable by others: a key held there authenticates nothing by itself.
    pub fn hmac_sha256(key: &[u8], message: &[u8]) -> [u8; 32] {
        let mut output = [0u8; 32];
        unsafe {
            host::host_crypto_hmac_sha256(
                key.as_ptr(),
                key.len() as u32,
                message.as_ptr(),
                message.len() as u32,
                output.as_mut_ptr(),
            );
        }
        output
    }

    /// Derive `N` bytes with HKDF-SHA256 (RFC 5869). `None` when `N` is 0 or more
    /// than 8160.
    pub fn hkdf_sha256<const N: usize>(ikm: &[u8], salt: &[u8], info: &[u8]) -> Option<[u8; N]> {
        let mut output = [0u8; N];
        let result = unsafe {
            host::host_crypto_hkdf_sha256(
                ikm.as_ptr(),
                ikm.len() as u32,
                salt.as_ptr(),
                salt.len() as u32,
                info.as_ptr(),
                info.len() as u32,
                output.as_mut_ptr(),
                N as u32,
            )
        };
        (result == N as i32 && N > 0).then_some(output)
    }

    /// Verify an Ed25519 signature whose message is a 32-byte digest (how
    /// Accumulate signs). It is plain Ed25519 over those bytes, not Ed25519ph.
    pub fn ed25519_verify_hash(
        digest: &[u8; 32],
        signature: &[u8; 64],
        public_key: &[u8; 32],
    ) -> bool {
        unsafe {
            host::host_crypto_ed25519_verify_hash(
                digest.as_ptr(),
                signature.as_ptr(),
                public_key.as_ptr(),
            ) == 1
        }
    }

    /// Verify one aggregate BLS12-381 signature: `public_keys[i]` signed
    /// `messages[i]`, 1 to 1024 signers. The messages must all differ, or the call
    /// is refused with `InvalidArgument`: over a repeated message this scheme's
    /// aggregates can be forged with a chosen key. When everyone signs one
    /// statement, have each signer put their own public key in the message.
    pub fn bls12_381_verify_aggregate<const N: usize>(
        public_keys: &[[u8; 48]; N],
        messages: &[&[u8]; N],
        signature: &[u8; 96],
    ) -> Result<bool, Error> {
        let table = segments(messages);
        let result = unsafe {
            host::host_crypto_bls12_381_verify_aggregate(
                public_keys.as_ptr() as *const u8,
                table.as_ptr(),
                N as u32,
                signature.as_ptr(),
            )
        };
        match result {
            1 => Ok(true),
            0 => Ok(false),
            _ => Err(Error::InvalidArgument),
        }
    }

    /// Whether `leaf` is the `index`-th leaf of the binary SHA-256 tree under
    /// `root`; `siblings` run from the leaf up, at most 64. The tree hashes nodes
    /// with no tag, so make a leaf the hash of data that is never 64 bytes long, or
    /// an inner node could be passed off as a leaf.
    pub fn merkle_verify(
        root: &[u8; 32],
        leaf: &[u8; 32],
        index: u64,
        siblings: &[[u8; 32]],
    ) -> bool {
        unsafe {
            host::host_crypto_merkle_verify(
                root.as_ptr(),
                leaf.as_ptr(),
                index,
                siblings.as_ptr() as *const u8,
                siblings.len() as u32,
            ) == 1
        }
    }

    /// What a verified plasma proof shows.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct PlasmaClaim {
        /// The state root the operator signed.
        pub root: [u8; 32],
        /// The leaf the root holds.
        pub leaf: [u8; 32],
        /// The leaf's index.
        pub index: u64,
    }

    /// Verify a plasma proof made by `operator`, the public key this contract
    /// trusts (32-byte Ed25519, or 33- or 65-byte secp256k1). `None` unless that
    /// key signed the root and the root holds the leaf.
    pub fn plasma_verify(proof: &[u8], operator: &[u8]) -> Option<PlasmaClaim> {
        let mut output = [0u8; 72];
        let result = unsafe {
            host::host_crypto_plasma_verify(
                proof.as_ptr(),
                proof.len() as u32,
                operator.as_ptr(),
                operator.len() as u32,
                output.as_mut_ptr(),
            )
        };
        if result != 1 {
            return None;
        }
        let (mut root, mut leaf, mut index) = ([0u8; 32], [0u8; 32], [0u8; 8]);
        root.copy_from_slice(&output[..32]);
        leaf.copy_from_slice(&output[32..64]);
        index.copy_from_slice(&output[64..]);
        Some(PlasmaClaim {
            root,
            leaf,
            index: u64::from_be_bytes(index),
        })
    }

    /// The address the node gives a contract deployed under `authority` with
    /// `salt` (1 to 32 bytes).
    pub fn contract_address(authority: &Address, salt: &[u8]) -> Option<Address> {
        let mut output = [0u8; 64];
        let result = unsafe {
            host::host_crypto_contract_address(
                authority.as_bytes().as_ptr(),
                authority.as_bytes().len() as u32,
                salt.as_ptr(),
                salt.len() as u32,
                output.as_mut_ptr(),
            )
        };
        if result <= 0 || result as usize > output.len() {
            return None;
        }
        Address::from_bytes(&output[..result as usize])
    }

    /// Hash an address to a 32-byte value (for event indexing)
    pub fn hash_address(address: &Address) -> [u8; 32] {
        sha256(address.as_bytes()).0
    }

    /// Hash a U256 to a 32-byte value (for event indexing)
    pub fn hash_u256(value: &U256) -> [u8; 32] {
        value.to_be_bytes()
    }
}

// =============================================================================
// Cross-Contract Calls Module
// =============================================================================

/// Cross-contract call functionality
pub mod calls {
    use super::*;

    /// Call another contract
    ///
    /// Executes a function on another contract and returns the result.
    #[cfg(feature = "alloc")]
    pub fn call(address: &Address, input: &[u8]) -> Result<alloc::vec::Vec<u8>, Error> {
        let address_bytes = address.as_bytes();
        let mut output = alloc::vec![0u8; 65536];

        let result = unsafe {
            host::host_call_contract(
                address_bytes.as_ptr(),
                address_bytes.len() as u32,
                input.as_ptr(),
                input.len() as u32,
                output.as_mut_ptr(),
            )
        };

        if result < 0 {
            Err(Error::from_code((-result) as u32))
        } else {
            output.truncate(result as usize);
            Ok(output)
        }
    }

    /// What the last `call`, `call_into` or `delegate_call` answered: the contract's output, or, when
    /// that contract ended the call itself (a revert, a failed assertion, a panic), the reason it
    /// gave. Empty when it gave none, and after a call the node refused.
    #[cfg(feature = "alloc")]
    pub fn return_data() -> alloc::vec::Vec<u8> {
        env::handed(|out, cap| unsafe { host::host_env_return_data(out, cap) })
    }

    /// Call another contract into a buffer
    pub fn call_into(address: &Address, input: &[u8], output: &mut [u8]) -> Result<usize, Error> {
        let address_bytes = address.as_bytes();

        let result = unsafe {
            host::host_call_contract(
                address_bytes.as_ptr(),
                address_bytes.len() as u32,
                input.as_ptr(),
                input.len() as u32,
                output.as_mut_ptr(),
            )
        };

        if result < 0 {
            Err(Error::from_code((-result) as u32))
        } else {
            Ok(result as usize)
        }
    }

    /// Delegate call to another contract
    ///
    /// Executes code from another contract in the context of this contract.
    /// Storage and caller remain the same as the calling contract.
    #[cfg(feature = "alloc")]
    pub fn delegate_call(address: &Address, input: &[u8]) -> Result<alloc::vec::Vec<u8>, Error> {
        let address_bytes = address.as_bytes();
        let mut output = alloc::vec![0u8; 65536];

        let result = unsafe {
            host::host_delegate_call(
                address_bytes.as_ptr(),
                address_bytes.len() as u32,
                input.as_ptr(),
                input.len() as u32,
                output.as_mut_ptr(),
            )
        };

        if result < 0 {
            Err(Error::from_code((-result) as u32))
        } else {
            output.truncate(result as usize);
            Ok(output)
        }
    }

    /// Build a function call with selector and encoded arguments
    pub fn build_call(selector: u32, args: &[u8], buffer: &mut [u8]) -> usize {
        let selector_bytes = selector.to_be_bytes();
        buffer[..4].copy_from_slice(&selector_bytes);
        buffer[4..4 + args.len()].copy_from_slice(args);
        4 + args.len()
    }
}

// =============================================================================
// Token Standards Module
// =============================================================================

/// Standard token interfaces
pub mod tokens {
    use super::*;

    /// ACU-20 (Fungible Token) function selectors
    pub mod acu20 {
        use super::*;

        /// Selector of `name`
        pub const NAME_SELECTOR: u32 = crate::utils::selector("name");
        /// Selector of `symbol`
        pub const SYMBOL_SELECTOR: u32 = crate::utils::selector("symbol");
        /// Selector of `decimals`
        pub const DECIMALS_SELECTOR: u32 = crate::utils::selector("decimals");
        /// Selector of `total_supply`
        pub const TOTAL_SUPPLY_SELECTOR: u32 = crate::utils::selector("total_supply");
        /// Selector of `balance_of`
        pub const BALANCE_OF_SELECTOR: u32 = crate::utils::selector("balance_of");
        /// Selector of `transfer`
        pub const TRANSFER_SELECTOR: u32 = crate::utils::selector("transfer");
        /// Selector of `approve`
        pub const APPROVE_SELECTOR: u32 = crate::utils::selector("approve");
        /// Selector of `allowance`
        pub const ALLOWANCE_SELECTOR: u32 = crate::utils::selector("allowance");
        /// Selector of `transfer_from`
        pub const TRANSFER_FROM_SELECTOR: u32 = crate::utils::selector("transfer_from");

        /// Transfer event signature
        pub const TRANSFER_EVENT: u32 = 0xddf252ad;
        /// Approval event signature
        pub const APPROVAL_EVENT: u32 = 0x8c5be1e5;

        /// ACU-20 Token Interface
        pub trait Token {
            /// Returns the name of the token
            fn name(&self) -> &str;

            /// Returns the symbol of the token
            fn symbol(&self) -> &str;

            /// Returns the number of decimals
            fn decimals(&self) -> u8;

            /// Returns the total supply
            fn total_supply(&self) -> U256;

            /// Returns the balance of an account
            fn balance_of(&self, owner: &Address) -> U256;

            /// Transfers tokens to a recipient
            fn transfer(&mut self, to: &Address, amount: &U256) -> Result<bool, Error>;

            /// Approves a spender to transfer tokens
            fn approve(&mut self, spender: &Address, amount: &U256) -> Result<bool, Error>;

            /// Returns the allowance for a spender
            fn allowance(&self, owner: &Address, spender: &Address) -> U256;

            /// Transfers tokens from one account to another (requires approval)
            fn transfer_from(
                &mut self,
                from: &Address,
                to: &Address,
                amount: &U256,
            ) -> Result<bool, Error>;
        }

        /// A ready-to-use, storage-backed ACU-20 fungible token — the
        /// OpenZeppelin `ERC20` analog. **Compose it** in your contract: hold an
        /// `Acu20`, `mint` an initial supply in your `#[init]`, and delegate the
        /// standard methods. It implements [`Token`] against the canonical
        /// `StorageMap` (balances/allowances/supply), with checked arithmetic
        /// (overflow/underflow → typed `Error`).
        ///
        /// ```ignore
        /// use infrix_sdk::prelude::*;
        /// use infrix_sdk::tokens::acu20::Acu20;
        ///
        /// #[contract]
        /// struct MyToken;
        /// #[contract_impl]
        /// impl MyToken {
        ///     #[init]
        ///     fn init(&mut self, supply: U256) -> Result<(), Error> {
        ///         Acu20::new("MyToken", "MTK", 18).mint(&env::caller(), &supply)
        ///     }
        ///     #[call]
        ///     fn transfer(&mut self, to: Address, amount: U256) -> Result<bool, Error> {
        ///         Acu20::new("MyToken", "MTK", 18).transfer(&to, &amount)
        ///     }
        /// }
        /// ```
        pub struct Acu20 {
            token_name: &'static str,
            token_symbol: &'static str,
            token_decimals: u8,
        }

        impl Acu20 {
            const BAL: &'static [u8] = b"acu20_bal_";
            const ALW: &'static [u8] = b"acu20_alw_";
            const SUP: &'static [u8] = b"acu20_sup_";

            /// Create a token facade with fixed metadata.
            pub const fn new(name: &'static str, symbol: &'static str, decimals: u8) -> Self {
                Self {
                    token_name: name,
                    token_symbol: symbol,
                    token_decimals: decimals,
                }
            }

            fn balances(&self) -> storage::StorageMap<'static> {
                storage::StorageMap::new(Self::BAL)
            }
            fn allowances(&self) -> storage::StorageMap<'static> {
                storage::StorageMap::new(Self::ALW)
            }
            fn supply(&self) -> storage::StorageMap<'static> {
                storage::StorageMap::new(Self::SUP)
            }

            /// Mint `amount` to `to`, increasing total supply. Call from `#[init]`
            /// or an owner-gated `#[call]`.
            pub fn mint(&self, to: &Address, amount: &U256) -> Result<(), Error> {
                let bal = self.balance_of(to);
                let new_bal = bal.checked_add(amount).ok_or(Error::Overflow)?;
                self.balances().set_encoded(to.as_bytes(), &new_bal)?;
                let sup = self.total_supply();
                let new_sup = sup.checked_add(amount).ok_or(Error::Overflow)?;
                self.supply().set_encoded(b"total", &new_sup)?;
                Ok(())
            }

            fn alw_key(owner: &Address, spender: &Address, buf: &mut [u8; 200]) -> usize {
                let o = owner.as_bytes();
                let s = spender.as_bytes();
                let mut n = 0usize;
                buf[n..n + o.len()].copy_from_slice(o);
                n += o.len();
                buf[n] = 0;
                n += 1;
                buf[n..n + s.len()].copy_from_slice(s);
                n + s.len()
            }

            fn move_tokens(
                &self,
                from: &Address,
                to: &Address,
                amount: &U256,
            ) -> Result<(), Error> {
                let from_bal = self.balance_of(from);
                let new_from = from_bal
                    .checked_sub(amount)
                    .ok_or(Error::InsufficientBalance)?;
                let to_bal = self.balance_of(to);
                let new_to = to_bal.checked_add(amount).ok_or(Error::Overflow)?;
                self.balances().set_encoded(from.as_bytes(), &new_from)?;
                self.balances().set_encoded(to.as_bytes(), &new_to)?;
                Ok(())
            }
        }

        impl Token for Acu20 {
            fn name(&self) -> &str {
                self.token_name
            }
            fn symbol(&self) -> &str {
                self.token_symbol
            }
            fn decimals(&self) -> u8 {
                self.token_decimals
            }

            fn total_supply(&self) -> U256 {
                self.supply()
                    .get_decoded::<U256>(b"total")
                    .unwrap_or(U256::ZERO)
            }
            fn balance_of(&self, owner: &Address) -> U256 {
                self.balances()
                    .get_decoded::<U256>(owner.as_bytes())
                    .unwrap_or(U256::ZERO)
            }
            fn transfer(&mut self, to: &Address, amount: &U256) -> Result<bool, Error> {
                let from = env::caller();
                self.move_tokens(&from, to, amount)?;
                Ok(true)
            }
            fn approve(&mut self, spender: &Address, amount: &U256) -> Result<bool, Error> {
                let owner = env::caller();
                let mut key = [0u8; 200];
                let n = Self::alw_key(&owner, spender, &mut key);
                self.allowances().set_encoded(&key[..n], amount)?;
                Ok(true)
            }
            fn allowance(&self, owner: &Address, spender: &Address) -> U256 {
                let mut key = [0u8; 200];
                let n = Self::alw_key(owner, spender, &mut key);
                self.allowances()
                    .get_decoded::<U256>(&key[..n])
                    .unwrap_or(U256::ZERO)
            }
            fn transfer_from(
                &mut self,
                from: &Address,
                to: &Address,
                amount: &U256,
            ) -> Result<bool, Error> {
                let spender = env::caller();
                let allowed = self.allowance(from, &spender);
                let new_allowed = allowed.checked_sub(amount).ok_or(Error::Unauthorized)?;
                let mut key = [0u8; 200];
                let n = Self::alw_key(from, &spender, &mut key);
                self.allowances().set_encoded(&key[..n], &new_allowed)?;
                self.move_tokens(from, to, amount)?;
                Ok(true)
            }
        }
    }

    /// ACU-721 (NFT) function selectors
    pub mod acu721 {
        use super::*;

        /// Selector of `owner_of`
        pub const OWNER_OF_SELECTOR: u32 = crate::utils::selector("owner_of");
        /// Selector of `balance_of`
        pub const BALANCE_OF_SELECTOR: u32 = crate::utils::selector("balance_of");
        /// Selector of `approve`
        pub const APPROVE_SELECTOR: u32 = crate::utils::selector("approve");
        /// Selector of `get_approved`
        pub const GET_APPROVED_SELECTOR: u32 = crate::utils::selector("get_approved");
        /// Selector of `set_approval_for_all`
        pub const SET_APPROVAL_FOR_ALL_SELECTOR: u32 = crate::utils::selector("set_approval_for_all");
        /// Selector of `is_approved_for_all`
        pub const IS_APPROVED_FOR_ALL_SELECTOR: u32 = crate::utils::selector("is_approved_for_all");
        /// Selector of `transfer_from`
        pub const TRANSFER_FROM_SELECTOR: u32 = crate::utils::selector("transfer_from");
        /// Selector of `safe_transfer_from`
        pub const SAFE_TRANSFER_FROM_SELECTOR: u32 = crate::utils::selector("safe_transfer_from");
        /// Selector of `token_uri`
        pub const TOKEN_URI_SELECTOR: u32 = crate::utils::selector("token_uri");

        /// Transfer event signature
        pub const TRANSFER_EVENT: u32 = 0xddf252ad;
        /// Approval event signature
        pub const APPROVAL_EVENT: u32 = 0x8c5be1e5;
        /// ApprovalForAll event signature
        pub const APPROVAL_FOR_ALL_EVENT: u32 = 0x17307eab;

        /// ACU-721 NFT Interface
        pub trait NFT {
            /// Returns the owner of a token
            fn owner_of(&self, token_id: &U256) -> Option<Address>;

            /// Returns the number of tokens owned by an address
            fn balance_of(&self, owner: &Address) -> U256;

            /// Approves an address to transfer a specific token
            fn approve(&mut self, to: &Address, token_id: &U256) -> Result<(), Error>;

            /// Returns the approved address for a token
            fn get_approved(&self, token_id: &U256) -> Option<Address>;

            /// Sets approval for all tokens owned by the caller
            fn set_approval_for_all(
                &mut self,
                operator: &Address,
                approved: bool,
            ) -> Result<(), Error>;

            /// Checks if an operator is approved for all tokens of an owner
            fn is_approved_for_all(&self, owner: &Address, operator: &Address) -> bool;

            /// Transfers a token from one address to another
            fn transfer_from(
                &mut self,
                from: &Address,
                to: &Address,
                token_id: &U256,
            ) -> Result<(), Error>;

            /// Returns the token URI for metadata
            fn token_uri(&self, token_id: &U256) -> Option<&str>;
        }

        /// A ready-to-use, storage-backed ACU-721 non-fungible token — the
        /// OpenZeppelin `ERC721` analog. **Compose it** in your contract: hold an
        /// `Acu721`, `mint` (or `mint_next`) in an owner-gated `#[call]`, and
        /// delegate the standard [`NFT`] methods. Ownership, per-owner balances,
        /// per-token approvals, and operator approvals live in the canonical
        /// `StorageMap`. It also carries EIP-2981-style default royalties
        /// (`set_default_royalty` / `royalty_info`) and a gas-friendly
        /// auto-increment mint (`mint_next`, the ERC721A-style convenience).
        ///
        /// ```ignore
        /// use infrix_sdk::prelude::*;
        /// use infrix_sdk::tokens::acu721::{Acu721, NFT};
        ///
        /// fn nft() -> Acu721 { Acu721::new("MyArt", "ART", "https://meta.example/") }
        ///
        /// #[contract] pub struct Collection {}
        /// #[contract_impl]
        /// impl Collection {
        ///     #[call] pub fn mint(&mut self, to: Address) -> Result<U256, Error> { nft().mint_next(&to) }
        ///     #[view] pub fn owner_of(&self, id: U256) -> Address {
        ///         nft().owner_of(&id).unwrap_or(Address::empty())
        ///     }
        /// }
        /// ```
        pub struct Acu721 {
            collection_name: &'static str,
            collection_symbol: &'static str,
            base_uri: &'static str,
        }

        impl Acu721 {
            const OWN: &'static [u8] = b"acu721_own_"; // token_id -> owner
            const BAL: &'static [u8] = b"acu721_bal_"; // owner    -> count
            const APP: &'static [u8] = b"acu721_app_"; // token_id -> approved
            const OPR: &'static [u8] = b"acu721_opr_"; // owner|operator -> bool
            const CNT: &'static [u8] = b"acu721_cnt_"; // next auto-increment id
            const ROY: &'static [u8] = b"acu721_roy_"; // recv -> Address, frac -> u16

            /// Create an NFT-collection facade with fixed metadata.
            pub const fn new(
                name: &'static str,
                symbol: &'static str,
                base_uri: &'static str,
            ) -> Self {
                Self {
                    collection_name: name,
                    collection_symbol: symbol,
                    base_uri,
                }
            }

            /// Collection name.
            pub fn name(&self) -> &str {
                self.collection_name
            }
            /// Collection symbol.
            pub fn symbol(&self) -> &str {
                self.collection_symbol
            }

            fn owners(&self) -> storage::StorageMap<'static> {
                storage::StorageMap::new(Self::OWN)
            }
            fn balances(&self) -> storage::StorageMap<'static> {
                storage::StorageMap::new(Self::BAL)
            }
            fn approvals(&self) -> storage::StorageMap<'static> {
                storage::StorageMap::new(Self::APP)
            }
            fn operators(&self) -> storage::StorageMap<'static> {
                storage::StorageMap::new(Self::OPR)
            }
            fn counter(&self) -> storage::StorageMap<'static> {
                storage::StorageMap::new(Self::CNT)
            }
            fn royalties(&self) -> storage::StorageMap<'static> {
                storage::StorageMap::new(Self::ROY)
            }

            fn opr_key(owner: &Address, operator: &Address, buf: &mut [u8; 200]) -> usize {
                let o = owner.as_bytes();
                let p = operator.as_bytes();
                let mut n = 0usize;
                buf[n..n + o.len()].copy_from_slice(o);
                n += o.len();
                buf[n] = 0;
                n += 1;
                buf[n..n + p.len()].copy_from_slice(p);
                n + p.len()
            }

            fn bump_balance(&self, owner: &Address, up: bool) -> Result<(), Error> {
                let cur = self.balance_of(owner);
                let next = if up {
                    cur.checked_add(&U256::ONE).ok_or(Error::Overflow)?
                } else {
                    cur.checked_sub(&U256::ONE).ok_or(Error::Underflow)?
                };
                self.balances().set_encoded(owner.as_bytes(), &next)
            }

            /// Mint `token_id` to `to`. Fails if the token already exists. Call
            /// from an owner-gated `#[call]` (compose with `access::Ownable`).
            pub fn mint(&self, to: &Address, token_id: &U256) -> Result<(), Error> {
                if self.owner_of(token_id).is_some() {
                    return Err(Error::InvalidState);
                }
                self.owners().set_encoded(&token_id.to_be_bytes(), to)?;
                self.bump_balance(to, true)
            }

            /// Mint the next sequential token id to `to`, returning it — the
            /// gas-friendly auto-increment mint (the ERC721A-style convenience).
            pub fn mint_next(&self, to: &Address) -> Result<U256, Error> {
                let id = self
                    .counter()
                    .get_decoded::<U256>(b"next")
                    .unwrap_or(U256::ZERO);
                self.mint(to, &id)?;
                let next = id.checked_add(&U256::ONE).ok_or(Error::Overflow)?;
                self.counter().set_encoded(b"next", &next)?;
                Ok(id)
            }

            /// Set the collection-wide EIP-2981 royalty: `fee_bps` basis points
            /// (e.g. 250 = 2.5%) paid to `receiver`.
            pub fn set_default_royalty(
                &self,
                receiver: &Address,
                fee_bps: u16,
            ) -> Result<(), Error> {
                self.royalties().set_encoded(b"recv", receiver)?;
                self.royalties().set_encoded(b"frac", &fee_bps)
            }

            /// EIP-2981: the royalty (receiver, amount) owed on a `sale_price`.
            pub fn royalty_info(&self, _token_id: &U256, sale_price: &U256) -> (Address, U256) {
                let receiver = self
                    .royalties()
                    .get_decoded::<Address>(b"recv")
                    .unwrap_or(Address::empty());
                let bps = self.royalties().get_decoded::<u16>(b"frac").unwrap_or(0);
                let amount = sale_price
                    .checked_mul(&U256::from(bps as u64))
                    .and_then(|v| v.checked_div(&U256::from(10000u64)))
                    .unwrap_or(U256::ZERO);
                (receiver, amount)
            }

            fn approved_or_owner(&self, spender: &Address, token_id: &U256) -> bool {
                match self.owner_of(token_id) {
                    None => false,
                    Some(owner) => {
                        &owner == spender
                            || self.get_approved(token_id).as_ref() == Some(spender)
                            || self.is_approved_for_all(&owner, spender)
                    }
                }
            }
        }

        impl NFT for Acu721 {
            fn owner_of(&self, token_id: &U256) -> Option<Address> {
                self.owners()
                    .get_decoded::<Address>(&token_id.to_be_bytes())
            }
            fn balance_of(&self, owner: &Address) -> U256 {
                self.balances()
                    .get_decoded::<U256>(owner.as_bytes())
                    .unwrap_or(U256::ZERO)
            }
            fn approve(&mut self, to: &Address, token_id: &U256) -> Result<(), Error> {
                let owner = self.owner_of(token_id).ok_or(Error::InvalidState)?;
                let caller = env::caller();
                if owner != caller && !self.is_approved_for_all(&owner, &caller) {
                    return Err(Error::Unauthorized);
                }
                self.approvals().set_encoded(&token_id.to_be_bytes(), to)
            }
            fn get_approved(&self, token_id: &U256) -> Option<Address> {
                self.approvals()
                    .get_decoded::<Address>(&token_id.to_be_bytes())
            }
            fn set_approval_for_all(
                &mut self,
                operator: &Address,
                approved: bool,
            ) -> Result<(), Error> {
                let owner = env::caller();
                let mut key = [0u8; 200];
                let n = Self::opr_key(&owner, operator, &mut key);
                self.operators().set_encoded(&key[..n], &approved)
            }
            fn is_approved_for_all(&self, owner: &Address, operator: &Address) -> bool {
                let mut key = [0u8; 200];
                let n = Self::opr_key(owner, operator, &mut key);
                self.operators()
                    .get_decoded::<bool>(&key[..n])
                    .unwrap_or(false)
            }
            fn transfer_from(
                &mut self,
                from: &Address,
                to: &Address,
                token_id: &U256,
            ) -> Result<(), Error> {
                let owner = self.owner_of(token_id).ok_or(Error::InvalidState)?;
                if &owner != from {
                    return Err(Error::InvalidArgument);
                }
                let caller = env::caller();
                if !self.approved_or_owner(&caller, token_id) {
                    return Err(Error::Unauthorized);
                }
                self.approvals().delete(&token_id.to_be_bytes());
                self.owners().set_encoded(&token_id.to_be_bytes(), to)?;
                self.bump_balance(from, false)?;
                self.bump_balance(to, true)
            }
            fn token_uri(&self, _token_id: &U256) -> Option<&str> {
                if self.base_uri.is_empty() {
                    None
                } else {
                    Some(self.base_uri)
                }
            }
        }
    }

    /// ACU-1155 (Multi-Token) function selectors
    pub mod acu1155 {
        use super::*;

        /// Selector of `balance_of`
        pub const BALANCE_OF_SELECTOR: u32 = crate::utils::selector("balance_of");
        /// Selector of `balance_of_batch`
        pub const BALANCE_OF_BATCH_SELECTOR: u32 = crate::utils::selector("balance_of_batch");
        /// Selector of `set_approval_for_all`
        pub const SET_APPROVAL_FOR_ALL_SELECTOR: u32 = crate::utils::selector("set_approval_for_all");
        /// Selector of `is_approved_for_all`
        pub const IS_APPROVED_FOR_ALL_SELECTOR: u32 = crate::utils::selector("is_approved_for_all");
        /// Selector of `safe_transfer_from`
        pub const SAFE_TRANSFER_FROM_SELECTOR: u32 = crate::utils::selector("safe_transfer_from");
        /// Selector of `safe_batch_transfer_from`
        pub const SAFE_BATCH_TRANSFER_FROM_SELECTOR: u32 = crate::utils::selector("safe_batch_transfer_from");
        /// Selector of `uri`
        pub const URI_SELECTOR: u32 = crate::utils::selector("uri");

        /// TransferSingle event signature
        pub const TRANSFER_SINGLE_EVENT: u32 = 0xc3d58168;
        /// TransferBatch event signature
        pub const TRANSFER_BATCH_EVENT: u32 = 0x4a39dc06;
        /// ApprovalForAll event signature
        pub const APPROVAL_FOR_ALL_EVENT: u32 = 0x17307eab;
        /// URI event signature
        pub const URI_EVENT: u32 = 0x6bb7ff70;

        /// ACU-1155 Multi-Token Interface
        pub trait MultiToken {
            /// Returns the balance of a specific token for an owner
            fn balance_of(&self, owner: &Address, token_id: &U256) -> U256;

            /// Sets approval for all tokens
            fn set_approval_for_all(
                &mut self,
                operator: &Address,
                approved: bool,
            ) -> Result<(), Error>;

            /// Checks if an operator is approved for all tokens
            fn is_approved_for_all(&self, owner: &Address, operator: &Address) -> bool;

            /// Transfers a single token type
            fn safe_transfer_from(
                &mut self,
                from: &Address,
                to: &Address,
                token_id: &U256,
                amount: &U256,
                data: &[u8],
            ) -> Result<(), Error>;

            /// Returns the URI for a token type
            fn uri(&self, token_id: &U256) -> Option<&str>;
        }

        /// A ready-to-use, storage-backed ACU-1155 multi-token — the OpenZeppelin
        /// `ERC1155` analog. One contract holds any mix of fungible and
        /// non-fungible token ids. **Compose it**: hold an `Acu1155`,
        /// `mint(to, id, amount)` in an owner-gated `#[call]`, and delegate the
        /// standard [`MultiToken`] methods. Per-(owner, id) balances and operator
        /// approvals live in the canonical `StorageMap`.
        ///
        /// ```ignore
        /// use infrix_sdk::prelude::*;
        /// use infrix_sdk::tokens::acu1155::{Acu1155, MultiToken};
        /// fn items() -> Acu1155 { Acu1155::new("https://meta.example/{id}") }
        /// ```
        pub struct Acu1155 {
            base_uri: &'static str,
        }

        impl Acu1155 {
            const BAL: &'static [u8] = b"acu1155_bal_"; // owner|token_id -> amount
            const OPR: &'static [u8] = b"acu1155_opr_"; // owner|operator -> bool

            /// Create a multi-token facade with a fixed base URI.
            pub const fn new(base_uri: &'static str) -> Self {
                Self { base_uri }
            }

            fn balances(&self) -> storage::StorageMap<'static> {
                storage::StorageMap::new(Self::BAL)
            }
            fn operators(&self) -> storage::StorageMap<'static> {
                storage::StorageMap::new(Self::OPR)
            }

            fn bal_key(owner: &Address, token_id: &U256, buf: &mut [u8; 200]) -> usize {
                let o = owner.as_bytes();
                let id = token_id.to_be_bytes();
                let mut n = 0usize;
                buf[n..n + o.len()].copy_from_slice(o);
                n += o.len();
                buf[n] = 0;
                n += 1;
                buf[n..n + 32].copy_from_slice(&id);
                n + 32
            }
            fn opr_key(owner: &Address, operator: &Address, buf: &mut [u8; 200]) -> usize {
                let o = owner.as_bytes();
                let p = operator.as_bytes();
                let mut n = 0usize;
                buf[n..n + o.len()].copy_from_slice(o);
                n += o.len();
                buf[n] = 0;
                n += 1;
                buf[n..n + p.len()].copy_from_slice(p);
                n + p.len()
            }

            /// Mint `amount` of `token_id` to `to`. Call from an owner-gated `#[call]`.
            pub fn mint(&self, to: &Address, token_id: &U256, amount: &U256) -> Result<(), Error> {
                let cur = self.balance_of(to, token_id);
                let next = cur.checked_add(amount).ok_or(Error::Overflow)?;
                let mut key = [0u8; 200];
                let n = Self::bal_key(to, token_id, &mut key);
                self.balances().set_encoded(&key[..n], &next)
            }
        }

        impl MultiToken for Acu1155 {
            fn balance_of(&self, owner: &Address, token_id: &U256) -> U256 {
                let mut key = [0u8; 200];
                let n = Self::bal_key(owner, token_id, &mut key);
                self.balances()
                    .get_decoded::<U256>(&key[..n])
                    .unwrap_or(U256::ZERO)
            }
            fn set_approval_for_all(
                &mut self,
                operator: &Address,
                approved: bool,
            ) -> Result<(), Error> {
                let owner = env::caller();
                let mut key = [0u8; 200];
                let n = Self::opr_key(&owner, operator, &mut key);
                self.operators().set_encoded(&key[..n], &approved)
            }
            fn is_approved_for_all(&self, owner: &Address, operator: &Address) -> bool {
                let mut key = [0u8; 200];
                let n = Self::opr_key(owner, operator, &mut key);
                self.operators()
                    .get_decoded::<bool>(&key[..n])
                    .unwrap_or(false)
            }
            fn safe_transfer_from(
                &mut self,
                from: &Address,
                to: &Address,
                token_id: &U256,
                amount: &U256,
                _data: &[u8],
            ) -> Result<(), Error> {
                let caller = env::caller();
                if &caller != from && !self.is_approved_for_all(from, &caller) {
                    return Err(Error::Unauthorized);
                }
                let from_bal = self.balance_of(from, token_id);
                let new_from = from_bal
                    .checked_sub(amount)
                    .ok_or(Error::InsufficientBalance)?;
                let to_bal = self.balance_of(to, token_id);
                let new_to = to_bal.checked_add(amount).ok_or(Error::Overflow)?;
                let mut fk = [0u8; 200];
                let flen = Self::bal_key(from, token_id, &mut fk);
                self.balances().set_encoded(&fk[..flen], &new_from)?;
                let mut tk = [0u8; 200];
                let tlen = Self::bal_key(to, token_id, &mut tk);
                self.balances().set_encoded(&tk[..tlen], &new_to)
            }
            fn uri(&self, _token_id: &U256) -> Option<&str> {
                if self.base_uri.is_empty() {
                    None
                } else {
                    Some(self.base_uri)
                }
            }
        }
    }
}

// =============================================================================
// Access Control Components (the OpenZeppelin Ownable / AccessControl analogs)
// =============================================================================

/// Reusable access-control components you compose in your contract.
pub mod access {
    use super::*;

    /// Single-owner access control (the `Ownable` analog). Set an owner in your
    /// `#[init]`, then gate privileged calls with `only_owner()`.
    pub struct Ownable {
        slot: &'static [u8],
    }
    impl Ownable {
        /// Namespace this component under a storage slot.
        pub const fn new(slot: &'static [u8]) -> Self {
            Self { slot }
        }
        /// The standard `ownable_` slot.
        pub const fn standard() -> Self {
            Self { slot: b"ownable_" }
        }
        fn map(&self) -> storage::StorageMap<'static> {
            storage::StorageMap::new(self.slot)
        }
        /// Set the initial owner (call once, from `#[init]`).
        pub fn init(&self, owner: &Address) -> Result<(), Error> {
            self.map().set_encoded(b"owner", owner)
        }
        /// The current owner, if set.
        pub fn owner(&self) -> Option<Address> {
            self.map().get_decoded::<Address>(b"owner")
        }
        /// Ok if the caller is the owner, else `Error::Unauthorized`. Fail-closed:
        /// if no owner is set, this denies.
        pub fn only_owner(&self) -> Result<(), Error> {
            match self.owner() {
                Some(o) if o == env::caller() => Ok(()),
                _ => Err(Error::Unauthorized),
            }
        }
        /// Transfer ownership (owner-gated).
        pub fn transfer_ownership(&self, new_owner: &Address) -> Result<(), Error> {
            self.only_owner()?;
            self.map().set_encoded(b"owner", new_owner)
        }
    }

    /// Role-based access control (the `AccessControl` analog). Grant/revoke named
    /// roles to addresses and gate calls with `only_role`.
    pub struct AccessControl {
        prefix: &'static [u8],
    }
    impl AccessControl {
        /// Namespace this component under a storage prefix.
        pub const fn new(prefix: &'static [u8]) -> Self {
            Self { prefix }
        }
        /// The standard `acl_` prefix.
        pub const fn standard() -> Self {
            Self { prefix: b"acl_" }
        }
        fn map(&self) -> storage::StorageMap<'static> {
            storage::StorageMap::new(self.prefix)
        }
        fn key(role: &[u8], who: &Address, buf: &mut [u8; 200]) -> usize {
            let a = who.as_bytes();
            let mut n = 0usize;
            buf[n..n + role.len()].copy_from_slice(role);
            n += role.len();
            buf[n] = 0;
            n += 1;
            buf[n..n + a.len()].copy_from_slice(a);
            n + a.len()
        }
        /// True if `who` holds `role`.
        pub fn has_role(&self, role: &[u8], who: &Address) -> bool {
            let mut k = [0u8; 200];
            let n = Self::key(role, who, &mut k);
            self.map().get_decoded::<bool>(&k[..n]).unwrap_or(false)
        }
        /// Grant `role` to `who`.
        pub fn grant_role(&self, role: &[u8], who: &Address) -> Result<(), Error> {
            let mut k = [0u8; 200];
            let n = Self::key(role, who, &mut k);
            self.map().set_encoded(&k[..n], &true)
        }
        /// Revoke `role` from `who`.
        pub fn revoke_role(&self, role: &[u8], who: &Address) -> Result<(), Error> {
            let mut k = [0u8; 200];
            let n = Self::key(role, who, &mut k);
            self.map().set_encoded(&k[..n], &false)
        }
        /// Ok if the caller holds `role`, else `Error::Unauthorized` (fail-closed).
        pub fn only_role(&self, role: &[u8]) -> Result<(), Error> {
            if self.has_role(role, &env::caller()) {
                Ok(())
            } else {
                Err(Error::Unauthorized)
            }
        }
    }
}

// =============================================================================
// Security Components (the OpenZeppelin Pausable analog)
// =============================================================================

/// Reusable security components you compose in your contract.
pub mod security {
    use super::*;

    /// A pausable switch (the `Pausable` analog). Gate calls with
    /// `when_not_paused()`; flip with `pause`/`unpause` (compose with
    /// `access::Ownable` to make them owner-gated).
    pub struct Pausable {
        slot: &'static [u8],
    }
    impl Pausable {
        /// Namespace this component under a storage slot.
        pub const fn new(slot: &'static [u8]) -> Self {
            Self { slot }
        }
        /// The standard `pausable_` slot.
        pub const fn standard() -> Self {
            Self { slot: b"pausable_" }
        }
        fn map(&self) -> storage::StorageMap<'static> {
            storage::StorageMap::new(self.slot)
        }
        /// True if currently paused.
        pub fn is_paused(&self) -> bool {
            self.map().get_decoded::<bool>(b"paused").unwrap_or(false)
        }
        /// Pause (gate this with `Ownable::only_owner`).
        pub fn pause(&self) -> Result<(), Error> {
            self.map().set_encoded(b"paused", &true)
        }
        /// Unpause.
        pub fn unpause(&self) -> Result<(), Error> {
            self.map().set_encoded(b"paused", &false)
        }
        /// Ok if not paused, else `Error::InvalidState`.
        pub fn when_not_paused(&self) -> Result<(), Error> {
            if self.is_paused() {
                Err(Error::InvalidState)
            } else {
                Ok(())
            }
        }
    }
}

// =============================================================================
// Utility Functions
// =============================================================================

/// Utility functions for contract development
pub mod utils {
    use super::*;

    /// The selector the node and `#[contract_impl]` dispatch a function by: FNV-1a over
    /// its name alone, not its argument types.
    pub const fn selector(name: &str) -> u32 {
        let bytes = name.as_bytes();
        let mut hash: u32 = 0x811c_9dc5;
        let mut i = 0;
        while i < bytes.len() {
            hash = (hash ^ bytes[i] as u32).wrapping_mul(0x0100_0193);
            i += 1;
        }
        hash
    }

    /// Calculate a storage slot for a mapping
    ///
    /// Uses keccak256(key || slot) similar to Solidity storage layout.
    pub fn mapping_slot(slot: &[u8; 32], key: &[u8]) -> Hash {
        let mut data = [0u8; 64];
        data[..key.len()].copy_from_slice(key);
        data[32..64].copy_from_slice(slot);
        crypto::keccak256(&data[..32 + key.len()])
    }

    /// Calculate a storage slot for a nested mapping
    ///
    /// Uses keccak256(key2 || keccak256(key1 || slot))
    pub fn nested_mapping_slot(slot: &[u8; 32], key1: &[u8], key2: &[u8]) -> Hash {
        let inner = mapping_slot(slot, key1);
        mapping_slot(&inner.0, key2)
    }

    /// Safe math operations that revert on overflow
    pub mod safe_math {
        use super::*;

        /// Add two U256 values, reverting on overflow
        pub fn add(a: &U256, b: &U256) -> Result<U256, Error> {
            a.checked_add(b).ok_or(Error::Overflow)
        }

        /// Subtract two U256 values, reverting on underflow
        pub fn sub(a: &U256, b: &U256) -> Result<U256, Error> {
            a.checked_sub(b).ok_or(Error::Underflow)
        }

        /// Multiply two U256 values, reverting on overflow
        pub fn mul(a: &U256, b: &U256) -> Result<U256, Error> {
            a.checked_mul(b).ok_or(Error::Overflow)
        }

        /// Divide two U256 values, reverting on division by zero
        pub fn div(a: &U256, b: &U256) -> Result<U256, Error> {
            if *b == U256::ZERO {
                return Err(Error::DivisionByZero);
            }
            a.checked_div(b).ok_or(Error::Overflow)
        }
    }

    /// Address validation utilities
    pub mod address {
        use super::*;

        /// Check if an address is the zero address
        pub fn is_zero(addr: &Address) -> bool {
            addr.as_bytes().iter().all(|&b| b == 0)
        }

        /// Require an address is not zero
        pub fn require_non_zero(addr: &Address) -> Result<(), Error> {
            if is_zero(addr) {
                Err(Error::ZeroAddress)
            } else {
                Ok(())
            }
        }
    }

    /// Reentrancy guard
    pub struct ReentrancyGuard {
        key: &'static [u8],
    }

    impl ReentrancyGuard {
        /// Create a new reentrancy guard
        pub const fn new(key: &'static [u8]) -> Self {
            Self { key }
        }

        /// Enter the guarded section
        pub fn enter(&self) -> Result<ReentrancyGuardLock<'_>, Error> {
            if storage::has(self.key) {
                return Err(Error::ReentrancyDetected);
            }
            storage::set(self.key, &[1]);
            Ok(ReentrancyGuardLock { guard: self })
        }
    }

    /// Lock that releases the reentrancy guard when dropped
    pub struct ReentrancyGuardLock<'a> {
        guard: &'a ReentrancyGuard,
    }

    impl<'a> Drop for ReentrancyGuardLock<'a> {
        fn drop(&mut self) {
            storage::delete(self.guard.key);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_queued_write_the_host_refuses_is_an_error() {
        let a = Address::from_bytes(b"acc://writer.acme/data").unwrap();
        let h = Hash([1; 32]);
        let refused = Error::from_code(1);
        assert_eq!(l0::queue_data(&a, &[b"a", b""], "", false), Err(refused));
        assert_eq!(l0::queue_data_to(&a, &a, &[b"a"]), Err(refused));
        assert_eq!(l0::queue_lite_data_account(&[b"a", b"n"]), Err(refused));
        assert_eq!(l0::queue_token_account(&a, &a, &[]), Err(refused));
        assert_eq!(l0::queue_data_account(&a, &[a.clone()]), Err(refused));
        assert_eq!(l0::queue_add_authority(&a, &a), Err(refused));
        assert_eq!(l0::queue_remove_authority(&a, &a), Err(refused));
        assert_eq!(l0::queue_add_key(&a, &h, Some(&a)), Err(refused));
        assert_eq!(l0::queue_set_key_delegate(&a, &h, None), Err(refused));
        assert_eq!(l0::queue_remove_key(&a, &h), Err(refused));
        assert_eq!(l0::queue_page_thresholds(&a, 1, 0, 0), Err(refused));
        assert_eq!(l0::append_data(&a, b"one"), Err(refused));
    }

    #[test]
    fn a_page_read_the_host_refuses_holds_no_credits_and_no_delegates() {
        let page = Address::from_bytes(b"acc://writer.acme/book/1").unwrap();
        assert_eq!(l0::get_credits(&page), 0);
        assert!(l0::get_delegates(&page).is_err());
    }

    #[test]
    fn a_token_selector_is_the_hash_the_node_dispatches_by() {
        // the values infrix-core's runtime.FunctionSelector gives these names
        assert_eq!(utils::selector(""), 0x811c_9dc5);
        assert_eq!(utils::selector("a"), 0xe40c_292c);
        assert_eq!(tokens::acu20::TRANSFER_SELECTOR, utils::selector("transfer"));
        assert_eq!(tokens::acu721::OWNER_OF_SELECTOR, utils::selector("owner_of"));
        assert_ne!(tokens::acu20::TRANSFER_SELECTOR, 0xa905_9cbb);
    }

    #[test]
    fn the_origin_is_read_from_the_transaction_record() {
        let record = br#"{"gasLimit":5,"hash":"00","origin":"acc://a.acme","value":"0"}"#;
        assert_eq!(env::origin_in(record), Address::from_str("acc://a.acme").unwrap());
        assert!(env::origin_in(br#"{"origin":""}"#).is_empty());
        assert!(env::origin_in(b"").is_empty());
    }

    #[test]
    fn delegates_are_the_books_a_page_names() {
        let book = |s: &str| Address::from_str(s).unwrap();
        let json = br#"{"signers":[{"delegate":"acc://a.acme/book","publicKeyHash":"aa"},{"delegate":"","publicKeyHash":"bb"},{"delegate":"acc://b.acme/book","publicKeyHash":""}]}"#;
        assert_eq!(
            l0::delegates_in(json),
            Ok(alloc::vec![book("acc://a.acme/book"), book("acc://b.acme/book")])
        );
        assert_eq!(l0::delegates_in(br#"{"signers":[]}"#), Ok(alloc::vec![]));
        assert_eq!(l0::delegates_in(&[0xff]), Err(Error::DecodingError));
    }

    #[test]
    fn test_storage_operations() {
        let key = b"test_key";
        let value = b"test_value";

        storage::set(key, value);
        assert!(storage::has(key));

        let retrieved = storage::get(key).unwrap();
        assert_eq!(retrieved.as_slice(), value);

        storage::delete(key);
        assert!(!storage::has(key));
    }

    #[test]
    fn test_storage_map() {
        let map = storage::StorageMap::new(b"balances_");
        let key = b"user1";
        let value = U256::from(1000u64);

        map.set_encoded(key, &value).unwrap();
        assert!(map.has(key));

        let retrieved: U256 = map.get_decoded(key).unwrap();
        assert_eq!(retrieved, value);

        map.delete(key);
        assert!(!map.has(key));
    }

    #[test]
    fn test_env_functions() {
        // Test that env functions don't panic
        let _ = env::block_height();
        let _ = env::block_time();
        let _ = env::gas_remaining();
        let _ = env::value();
    }

    // P0-003 (2026-05-02): the std/test host crypto mock now computes
    // real digests. The known-answer vectors below are taken from the
    // canonical test suites for each algorithm:
    //
    //   - SHA-256 / SHA3-256: NIST CSRC examples for "abc" / "" / NIST
    //     short-message vectors.
    //   - Keccak-256: the original Keccak team's reference vectors
    //     (matches Ethereum's keccak256 — distinct from SHA3-256 by
    //     padding rule).
    //   - Blake2b-256: RFC 7693 short-message vectors.
    //   - RIPEMD-160: ISO/IEC 10118-3 reference vectors.
    //
    // A green run of these tests is the canonical "no host crypto
    // mock returns unconditional success or zero output" gate the
    // milestone's done-when condition demands.
    #[test]
    fn test_crypto_hash_sha256_known_answer() {
        // RFC 6234 §8.5 single-block "abc" → ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad
        let want = hex::decode("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
            .unwrap();
        let got = crypto::sha256(b"abc");
        assert_eq!(
            got.0.to_vec(),
            want,
            "SHA-256(\"abc\") known-answer mismatch"
        );

        // FIPS 180-2 empty-string vector → e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855
        let want_empty =
            hex::decode("e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855")
                .unwrap();
        let got_empty = crypto::sha256(b"");
        assert_eq!(
            got_empty.0.to_vec(),
            want_empty,
            "SHA-256(\"\") known-answer mismatch"
        );
    }

    #[test]
    fn test_crypto_hash_sha3_256_known_answer() {
        // NIST FIPS 202 SHA3-256("") → a7ffc6f8bf1ed76651c14756a061d662f580ff4de43b49fa82d80a4b80f8434a
        let want_empty =
            hex::decode("a7ffc6f8bf1ed76651c14756a061d662f580ff4de43b49fa82d80a4b80f8434a")
                .unwrap();
        let got_empty = crypto::sha3_256(b"");
        assert_eq!(
            got_empty.0.to_vec(),
            want_empty,
            "SHA3-256(\"\") known-answer mismatch"
        );

        // SHA3-256("abc") → 3a985da74fe225b2045c172d6bd390bd855f086e3e9d525b46bfe24511431532
        let want_abc =
            hex::decode("3a985da74fe225b2045c172d6bd390bd855f086e3e9d525b46bfe24511431532")
                .unwrap();
        let got_abc = crypto::sha3_256(b"abc");
        assert_eq!(
            got_abc.0.to_vec(),
            want_abc,
            "SHA3-256(\"abc\") known-answer mismatch"
        );
    }

    #[test]
    fn test_crypto_hash_keccak256_known_answer() {
        // Ethereum keccak256("") → c5d2460186f7233c927e7db2dcc703c0e500b653ca82273b7bfad8045d85a470
        let want_empty =
            hex::decode("c5d2460186f7233c927e7db2dcc703c0e500b653ca82273b7bfad8045d85a470")
                .unwrap();
        let got_empty = crypto::keccak256(b"");
        assert_eq!(
            got_empty.0.to_vec(),
            want_empty,
            "Keccak-256(\"\") known-answer mismatch"
        );

        // Ethereum keccak256("abc") → 4e03657aea45a94fc7d47ba826c8d667c0d1e6e33a64a036ec44f58fa12d6c45
        let want_abc =
            hex::decode("4e03657aea45a94fc7d47ba826c8d667c0d1e6e33a64a036ec44f58fa12d6c45")
                .unwrap();
        let got_abc = crypto::keccak256(b"abc");
        assert_eq!(
            got_abc.0.to_vec(),
            want_abc,
            "Keccak-256(\"abc\") known-answer mismatch"
        );

        // Sanity: SHA3-256("abc") and Keccak-256("abc") differ (padding rule)
        assert_ne!(crypto::sha3_256(b"abc").0, crypto::keccak256(b"abc").0,
            "SHA3-256 and Keccak-256 must produce different digests for the same input (different padding)");
    }

    #[test]
    fn test_crypto_hash_blake2b_256_known_answer() {
        // Blake2b with 32-byte output (digest_length=32 is part of the
        // BLAKE2 personalization, so this is NOT Blake2b-512 truncated
        // to 32 bytes). The vectors below match the canonical
        // RustCrypto blake2 crate (blake2::Blake2b<U32>) which is the
        // industry-standard reference Rust implementation.
        //
        //   Blake2b-256("abc") =
        //     bddd813c634239723171ef3fee98579b94964e3bb1cb3e427262c8c068d52319
        //   Blake2b-256("")    =
        //     0e5751c026e543b2e8ab2eb06099daa1d1e5df47778f7787faab45cdf12fe3a8
        let want_abc =
            hex::decode("bddd813c634239723171ef3fee98579b94964e3bb1cb3e427262c8c068d52319")
                .unwrap();
        let got_abc = crypto::blake2b_256(b"abc");
        assert_eq!(
            got_abc.0.to_vec(),
            want_abc,
            "Blake2b-256(\"abc\") known-answer mismatch"
        );

        let want_empty =
            hex::decode("0e5751c026e543b2e8ab2eb06099daa1d1e5df47778f7787faab45cdf12fe3a8")
                .unwrap();
        let got_empty = crypto::blake2b_256(b"");
        assert_eq!(
            got_empty.0.to_vec(),
            want_empty,
            "Blake2b-256(\"\") known-answer mismatch"
        );
    }

    #[test]
    fn test_crypto_hash_ripemd160_known_answer() {
        // ISO/IEC 10118-3 — RIPEMD-160("abc") =
        // 8eb208f7e05d987a9b044a8e98c6b087f15a0bfc
        let want_abc = hex::decode("8eb208f7e05d987a9b044a8e98c6b087f15a0bfc").unwrap();
        let got_abc = crypto::ripemd160(b"abc");
        assert_eq!(
            got_abc.to_vec(),
            want_abc,
            "RIPEMD-160(\"abc\") known-answer mismatch"
        );

        // RIPEMD-160("") = 9c1185a5c5e9fc54612808977ee8f548b2258d31
        let want_empty = hex::decode("9c1185a5c5e9fc54612808977ee8f548b2258d31").unwrap();
        let got_empty = crypto::ripemd160(b"");
        assert_eq!(
            got_empty.to_vec(),
            want_empty,
            "RIPEMD-160(\"\") known-answer mismatch"
        );
    }

    #[test]
    fn test_crypto_ed25519_verify_positive_and_negative() {
        // RFC 8032 §7.1 test vector 1:
        //   secret: 9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60
        //   public: d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a
        //   message: ""
        //   signature:
        //     e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e065224901555fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b
        use ed25519_dalek::{SecretKey, SigningKey};
        let secret_bytes: [u8; 32] =
            hex::decode("9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60")
                .unwrap()
                .try_into()
                .unwrap();
        let signing_key = SigningKey::from_bytes(&SecretKey::from(secret_bytes));
        let verifying_key = signing_key.verifying_key();

        let pub_bytes = verifying_key.to_bytes();
        assert_eq!(
            hex::encode(pub_bytes),
            "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a",
            "ed25519 RFC 8032 vector 1 public key mismatch"
        );

        let sig_hex = "e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e065224901555fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b";
        let sig_bytes: [u8; 64] = hex::decode(sig_hex).unwrap().try_into().unwrap();

        // Positive — RFC 8032 vector verifies.
        assert!(
            crypto::ed25519_verify(b"", &sig_bytes, &pub_bytes),
            "ed25519_verify must accept the canonical RFC 8032 vector 1 signature"
        );

        // Negative — flipped first signature byte must fail.
        let mut tampered = sig_bytes;
        tampered[0] ^= 0x01;
        assert!(
            !crypto::ed25519_verify(b"", &tampered, &pub_bytes),
            "ed25519_verify must reject a tampered signature (P0-003 — no unconditional success)"
        );

        // Negative — wrong message must fail.
        assert!(
            !crypto::ed25519_verify(b"different message", &sig_bytes, &pub_bytes),
            "ed25519_verify must reject a different message under the same signature"
        );

        // Negative — flipped public-key byte must fail.
        let mut wrong_pub = pub_bytes;
        wrong_pub[31] ^= 0x01;
        assert!(
            !crypto::ed25519_verify(b"", &sig_bytes, &wrong_pub),
            "ed25519_verify must reject a tampered public key"
        );
    }

    #[test]
    fn test_crypto_secp256k1_verify_positive_and_negative_round_trip() {
        // Generate a fresh ECDSA keypair, sign a message digest, then
        // verify positive + tampered + wrong-message + wrong-pubkey
        // and exercise the recover round-trip.
        use k256::ecdsa::{signature::hazmat::PrehashSigner, Signature, SigningKey, VerifyingKey};

        let mut rng = rand_core::OsRng;
        let signing_key = SigningKey::random(&mut rng);
        let verifying_key = signing_key.verifying_key();

        let msg = b"infrix-sdk p0-003 secp256k1 round trip";
        let digest = crypto::sha256(msg);

        // The host hashes the message, so the signature is over its digest.
        let signature: Signature = signing_key.sign_prehash(&digest.0).unwrap();
        let sig_bytes: [u8; 64] = signature.to_bytes().into();

        let pub_bytes = verifying_key.to_sec1_bytes();
        assert_eq!(
            pub_bytes.len(),
            33,
            "secp256k1 verifying key must be 33-byte SEC1 compressed form"
        );
        let mut pub_arr = [0u8; 33];
        pub_arr.copy_from_slice(&pub_bytes);

        // Positive.
        assert!(
            crypto::secp256k1_verify(msg, &sig_bytes, &pub_arr),
            "secp256k1_verify must accept a freshly-produced signature"
        );

        // Negative — another message, and the digest passed as the message.
        assert!(
            !crypto::secp256k1_verify(b"another message", &sig_bytes, &pub_arr),
            "secp256k1_verify must reject a different message under the same signature"
        );
        assert!(
            !crypto::secp256k1_verify(&digest.0, &sig_bytes, &pub_arr),
            "secp256k1_verify hashes its message: the digest is not the message that was signed"
        );

        // Negative — flipped signature byte.
        let mut tampered_sig = sig_bytes;
        tampered_sig[10] ^= 0x01;
        assert!(
            !crypto::secp256k1_verify(msg, &tampered_sig, &pub_arr),
            "secp256k1_verify must reject a tampered signature"
        );

        // Negative — different keypair's pubkey.
        let other = SigningKey::random(&mut rng);
        let other_pub = other.verifying_key().to_sec1_bytes();
        let mut other_arr = [0u8; 33];
        other_arr.copy_from_slice(&other_pub);
        assert!(
            !crypto::secp256k1_verify(msg, &sig_bytes, &other_arr),
            "secp256k1_verify must reject a signature against a different verifying key"
        );

        // Recover round-trip — produce a signature with explicit
        // RecoveryId, recover the public key, compare against the
        // canonical 65-byte uncompressed SEC1 encoding of the
        // original verifying key.
        let (recoverable_sig, recid) = signing_key.sign_prehash_recoverable(&digest.0).unwrap();
        let recoverable_bytes: [u8; 64] = recoverable_sig.to_bytes().into();
        let recovered = crypto::secp256k1_recover(&digest.0, &recoverable_bytes, recid.to_byte());
        let recovered = recovered.expect("secp256k1_recover must succeed for a valid signature");
        let want = VerifyingKey::recover_from_prehash(&digest.0, &recoverable_sig, recid)
            .unwrap()
            .to_encoded_point(false);
        assert_eq!(
            &recovered[..],
            want.as_bytes(),
            "secp256k1_recover must round-trip the canonical 65-byte uncompressed pubkey"
        );

        // Negative — flipped digest byte must produce a different recovered key.
        let mut wrong_recover_digest = digest.0;
        wrong_recover_digest[5] ^= 0x01;
        if let Some(other_recovered) =
            crypto::secp256k1_recover(&wrong_recover_digest, &recoverable_bytes, recid.to_byte())
        {
            assert_ne!(&other_recovered[..], want.as_bytes(),
                "secp256k1_recover must produce a different pubkey for a tampered digest (no unconditional success)");
        }

        // Negative — bad recovery_id must fail.
        let bad_recover = crypto::secp256k1_recover(&digest.0, &recoverable_bytes, 99);
        assert!(
            bad_recover.is_none(),
            "secp256k1_recover must reject an out-of-range recovery_id"
        );

        // Negative — non-32-byte digest must fail.
        let bad_msg_recover =
            crypto::secp256k1_recover(&[0u8; 31], &recoverable_bytes, recid.to_byte());
        assert!(
            bad_msg_recover.is_none(),
            "secp256k1_recover must reject a digest of incorrect length"
        );
    }

    #[test]
    fn test_crypto_512_bit_hashes_and_segments() {
        let head = |h: [u8; 64]| hex::encode(&h[..16]);
        assert_eq!(
            head(crypto::sha512(b"abc")),
            "ddaf35a193617abacc417349ae204131"
        );
        assert_eq!(
            head(crypto::sha3_512(b"abc")),
            "b751850b1a57168a5693cd924b6b096e"
        );
        assert_eq!(
            head(crypto::blake2b_512(b"abc")),
            "ba80a53f981c4d0d6a2797b69f12f6e9"
        );
        assert_eq!(
            crypto::sha256_multi(&[b"a", b"", b"bc"]).0,
            crypto::sha256(b"abc").0
        );
        assert_eq!(
            crypto::keccak256_multi(&[b"ab", b"c"]).0,
            crypto::keccak256(b"abc").0
        );
        assert_eq!(crypto::sha256_multi(&[]).0, crypto::sha256(b"").0);
    }

    #[test]
    fn test_crypto_hmac_and_hkdf_match_published_vectors() {
        // RFC 4231 cases 2 and 6 (a key longer than a block), RFC 5869 A.1 and A.3 (no salt).
        assert_eq!(
            hex::encode(crypto::hmac_sha256(
                b"Jefe",
                b"what do ya want for nothing?"
            )),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
        assert_eq!(
            hex::encode(crypto::hmac_sha256(
                &[0xaa; 131],
                b"Test Using Larger Than Block-Size Key - Hash Key First"
            )),
            "60e431591ee0b67f0d8a26aacbf5b77f8e0bc6213728c5140546040f0ee37f54"
        );
        let salt = hex::decode("000102030405060708090a0b0c").unwrap();
        let info = hex::decode("f0f1f2f3f4f5f6f7f8f9").unwrap();
        assert_eq!(
            hex::encode(crypto::hkdf_sha256::<42>(&[0x0b; 22], &salt, &info).unwrap()),
            "3cb25f25faacd57a90434f64d0362f2a2d2d0a90cf1a5a4c5db02d56ecc4c5bf34007208d5b887185865"
        );
        assert_eq!(
            hex::encode(crypto::hkdf_sha256::<42>(&[0x0b; 22], b"", b"").unwrap()),
            "8da4e775a563c18f715f802a063c5a31b8a11f5c5ee1879ec3454e5f3c738d2d9d201395faa4b61a96c8"
        );
        assert!(crypto::hkdf_sha256::<0>(b"k", b"", b"").is_none());
        assert!(crypto::hkdf_sha256::<8161>(b"k", b"", b"").is_none());
    }

    fn four_leaves() -> ([[u8; 32]; 4], [u8; 32], [[u8; 32]; 2]) {
        let leaves = [0u8, 1, 2, 3].map(|i| crypto::sha256(&[i]).0);
        let left = crypto::sha256_multi(&[&leaves[0], &leaves[1]]).0;
        let right = crypto::sha256_multi(&[&leaves[2], &leaves[3]]).0;
        (
            leaves,
            crypto::sha256_multi(&[&left, &right]).0,
            [leaves[3], left],
        )
    }

    #[test]
    fn test_crypto_merkle_binds_the_index() {
        let (leaves, root, siblings) = four_leaves();
        for index in 0..16 {
            assert_eq!(
                crypto::merkle_verify(&root, &leaves[2], index, &siblings),
                index == 2
            );
        }
        assert!(!crypto::merkle_verify(&root, &leaves[1], 2, &siblings));
        assert!(crypto::merkle_verify(&root, &root, 0, &[]));
    }

    #[test]
    fn test_crypto_plasma_is_the_named_operators_proof() {
        use ed25519_dalek::{Signer, SigningKey};
        let (leaves, root, siblings) = four_leaves();
        let make = |k: &SigningKey, index: u64| {
            let mut p = vec![1u8];
            p.extend(root);
            p.extend(leaves[2]);
            p.extend(index.to_be_bytes());
            p.extend([0, 2]);
            siblings.iter().for_each(|s| p.extend(s));
            p.push(32);
            p.extend(k.verifying_key().to_bytes());
            p.extend(k.sign(&root).to_bytes());
            p
        };
        let (operator, other) = (
            SigningKey::from_bytes(&[4; 32]),
            SigningKey::from_bytes(&[5; 32]),
        );
        let key = operator.verifying_key().to_bytes();
        let want = crypto::PlasmaClaim {
            root,
            leaf: leaves[2],
            index: 2,
        };
        assert_eq!(crypto::plasma_verify(&make(&operator, 2), &key), Some(want));
        assert_eq!(crypto::plasma_verify(&make(&other, 2), &key), None);
        assert_eq!(crypto::plasma_verify(&make(&operator, 6), &key), None);
        assert_eq!(crypto::plasma_verify(&make(&operator, 2)[..90], &key), None);
        assert_eq!(crypto::plasma_verify(b"", &key), None);
        assert!(crypto::ed25519_verify_hash(
            &root,
            &operator.sign(&root).to_bytes(),
            &key
        ));
        assert!(!crypto::ed25519_verify_hash(
            &leaves[0],
            &operator.sign(&root).to_bytes(),
            &key
        ));
    }

    #[test]
    fn test_crypto_contract_address_is_the_nodes() {
        // The node's own derivation: protocol.ComputeContractAddress.
        let alice = Address::from_str("acc://alice.acme").unwrap();
        let got = crypto::contract_address(&alice, b"salt").unwrap();
        assert_eq!(
            got.as_bytes(),
            b"acc://c800969f41e1df9a5ed06ae2703d88df940d16513.acme"
        );
        assert!(crypto::contract_address(&alice, b"").is_none());
        assert!(crypto::contract_address(&alice, &[1; 33]).is_none());
        assert!(crypto::contract_address(&Address::empty(), b"salt").is_none());
    }

    #[test]
    fn test_crypto_bls_aggregate_refuses_a_repeated_message() {
        let (keys, sig) = ([[0u8; 48]; 2], [0u8; 96]);
        assert_eq!(
            crypto::bls12_381_verify_aggregate(&keys, &[b"a", b"b"], &sig),
            Ok(false)
        );
        assert_eq!(
            crypto::bls12_381_verify_aggregate(&keys, &[b"a", b"a"], &sig),
            Err(Error::InvalidArgument)
        );
        assert_eq!(
            crypto::bls12_381_verify_aggregate(&[], &[], &sig),
            Err(Error::InvalidArgument)
        );
    }

    #[test]
    fn test_crypto_bls12_381_verify_fails_closed_in_test_mode() {
        // P0-003 documented error path: the std/test mock host
        // intentionally fails BLS12-381 verification rather than
        // returning an unconditional success. wasm32 builds reach a
        // real BLS12-381 verifier through the host import.
        let msg = b"any message";
        let sig = [0u8; 96];
        let pubkey = [0u8; 48];
        assert!(!crypto::bls12_381_verify(msg, &sig, &pubkey),
            "bls12_381_verify must NOT return unconditional success in std/test mode (P0-003 — fail-closed)");
    }

    #[test]
    fn a_panic_is_told_with_its_place_however_long_it_is() {
        let at = core::panic::Location::caller();
        let place = format!(" ({}:{}:{})", at.file(), at.line(), at.column());
        let line = |said: &str| {
            let line = env::PanicLine::new(format_args!("{said}"), Some(at));
            String::from_utf8(line.as_bytes().to_vec()).expect("it is cut between characters")
        };
        assert_eq!(line("no owner"), format!("no owner{place}"));
        assert_eq!(
            line(&"x".repeat(5000)),
            format!("{}{place}", "x".repeat(800))
        );
        // three bytes a character: 266 of them fit in 800
        assert_eq!(
            line(&"\u{20ac}".repeat(400)),
            format!("{}{place}", "\u{20ac}".repeat(266))
        );
    }

    #[test]
    fn a_disclosure_is_read_as_the_node_writes_it() {
        let mut answer = vec![2, 0, 0, 0];
        for (at, byte) in [(1u32, 7u8), (300, 9)] {
            answer.extend_from_slice(&at.to_le_bytes());
            answer.extend_from_slice(&[byte; 32]);
        }
        let read = crypto::Disclosure::read(&answer).expect("the node's own layout");
        assert_eq!(read.hidden, 2);
        assert_eq!(read.messages, [(1, [7; 32]), (300, [9; 32])]);
        assert_eq!(read.message(300), Some(&[9; 32]));
        assert_eq!(read.message(0), None);
        for cut in [0, 3, 5, answer.len() - 1] {
            assert_eq!(crypto::Disclosure::read(&answer[..cut]), None);
        }
        assert_eq!(
            crypto::disclosed_messages(b"{}"),
            Err(Error::InvalidArgument)
        );
    }

    #[test]
    fn data_of_any_length_is_read_whole() {
        let asked = core::cell::RefCell::new(Vec::new());
        let long = env::handed(|out, cap| {
            asked.borrow_mut().push(cap);
            if cap < 5000 {
                return Error::BufferTooSmall.result_code();
            }
            unsafe { core::ptr::write_bytes(out, 7, 5000) };
            5000
        });
        assert_eq!(long, vec![7u8; 5000]);
        assert_eq!(asked.into_inner(), [1024, 2048, 4096, 8192]);
        assert!(std::panic::catch_unwind(|| env::handed(|_, _| -5)).is_err());
        assert!(env::tx_data().is_empty() && calls::return_data().is_empty());
    }

    #[test]
    fn test_safe_math() {
        let a = U256::from(100u64);
        let b = U256::from(50u64);

        assert_eq!(utils::safe_math::add(&a, &b).unwrap(), U256::from(150u64));
        assert_eq!(utils::safe_math::sub(&a, &b).unwrap(), U256::from(50u64));
        assert_eq!(utils::safe_math::mul(&a, &b).unwrap(), U256::from(5000u64));
        assert_eq!(utils::safe_math::div(&a, &b).unwrap(), U256::from(2u64));

        // Test division by zero
        assert!(utils::safe_math::div(&a, &U256::ZERO).is_err());

        // Test underflow
        assert!(utils::safe_math::sub(&b, &a).is_err());
    }

    #[test]
    fn test_reentrancy_guard() {
        let guard = utils::ReentrancyGuard::new(b"__reentrancy_lock");

        {
            let _lock = guard.enter().unwrap();
            // Should fail to enter again
            assert!(guard.enter().is_err());
        }

        // Should succeed after lock is dropped
        assert!(guard.enter().is_ok());
    }
}
