//! Shadow State — confidential contract state.
//!
//! A contract keeps a confidential value in its storage like any other, and
//! declares in its schema who may read each key. The node asks that declaration
//! at every door that reads the contract's state for someone else. The contract
//! itself reads all of its state.
//!
//! What a contract puts where that declaration does not reach, such as an event, a
//! return value or an argument of another contract, it can seal first with
//! [`encrypt`]. Only the same contract, on a node with the same key seed, opens it.
//!
//! # Example
//!
//! ```ignore
//! use infrix_sdk::shadow;
//!
//! // The schema's visibility says who may read this key: "salary_*" is authority_only.
//! shadow::set("salary_alice", &85000u64.to_le_bytes());
//! let salary = shadow::get("salary_alice");
//!
//! // Refuse to say in an event what the schema keeps from its readers.
//! if shadow::level("salary_alice") != shadow::visibility::PUBLIC {
//!     let sealed = shadow::encrypt(&85000u64.to_le_bytes());
//! }
//! ```
use crate::alloc::{string::String, vec::Vec};
use crate::storage;

#[cfg(target_arch = "wasm32")]
mod host_shadow {
    #[link(wasm_import_module = "infrix")]
    extern "C" {
        /// 0 public, 1 owner_read, 2 authority_only, 3 private, or a negated result
        /// code.
        pub fn host_shadow_level(key_ptr: *const u8, key_len: u32) -> i32;
        /// The length written to `out_ptr`, or a negated result code.
        pub fn host_shadow_encrypt(
            data_ptr: *const u8,
            data_len: u32,
            out_ptr: *mut u8,
            out_cap: u32,
        ) -> i32;
        /// The length written to `out_ptr`, -1 for data this contract did not seal,
        /// or a negated result code.
        pub fn host_shadow_decrypt(
            data_ptr: *const u8,
            data_len: u32,
            out_ptr: *mut u8,
            out_cap: u32,
        ) -> i32;
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn panic_native_shadow_host(function: &str) -> ! {
    panic!("{function}: a contract's visibility and keys are only available in the Infrix WASM runtime")
}

/// What sealing adds to the data: a 12-byte nonce before it and a 16-byte tag after.
pub const SEAL_OVERHEAD: usize = 28;

/// Visibility levels for storage keys.
pub mod visibility {
    /// Anyone may read the key.
    pub const PUBLIC: &str = "public";
    /// The identity the key names may read it, as `acc://alice.acme` for `balance_alice`.
    pub const OWNER_READ: &str = "owner_read";
    /// The contract's authority may read the key.
    pub const AUTHORITY_ONLY: &str = "authority_only";
    /// Only the contract may read the key.
    pub const PRIVATE: &str = "private";
}

/// A value read together with who else may read it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrivateValue {
    /// The value, opened when the contract had sealed it.
    pub data: Vec<u8>,
    /// The level the contract declares for the key: one of [`visibility`].
    pub level: String,
    /// Whether the value was stored sealed by [`encrypt`].
    pub decrypted: bool,
}

/// Store a value. Who may read it is what the contract's schema declares for the
/// key; a contract that declares no visibility keeps nothing from anyone.
///
/// # Cost
/// As [`storage::set`].
pub fn set(key: &str, value: &[u8]) {
    storage::set(key.as_bytes(), value)
}

/// Read a value the contract stored, whatever its level. `None` if the key does not
/// exist.
///
/// # Cost
/// As [`storage::get`].
pub fn get(key: &str) -> Option<Vec<u8>> {
    storage::get(key.as_bytes())
}

/// Read a value with its level, and open it if it was stored sealed. `None` if the
/// key does not exist. The manifest must declare `"storage:encrypted_read"`.
///
/// # Cost
/// As [`storage::get`], [`level`] and [`decrypt`] together.
pub fn read(key: &str) -> Option<PrivateValue> {
    let stored = get(key)?;
    let level = String::from(level(key));
    Some(match decrypt(&stored) {
        Some(data) => PrivateValue {
            data,
            level,
            decrypted: true,
        },
        None => PrivateValue {
            data: stored,
            level,
            decrypted: false,
        },
    })
}

/// The visibility level the contract's schema declares for a storage key: one of
/// [`visibility`].
///
/// # Panics
///
/// For a key longer than a storage key may be.
///
/// # Cost
/// 100 gas and 5 for each visibility rule the contract declares.
pub fn level(key: &str) -> &'static str {
    #[cfg(target_arch = "wasm32")]
    {
        match unsafe { host_shadow::host_shadow_level(key.as_ptr(), key.len() as u32) } {
            0 => visibility::PUBLIC,
            1 => visibility::OWNER_READ,
            2 => visibility::AUTHORITY_ONLY,
            3 => visibility::PRIVATE,
            code => panic!("level: error {code}"),
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = key;
        panic_native_shadow_host("level")
    }
}

/// Seal data under the contract's own key, which the node derives and no contract
/// sees. Only this contract opens it, with [`decrypt`], on a node with the same key
/// seed. The manifest must declare `"storage:encrypted_write"`.
///
/// The same data seals to the same bytes, so that a call can be run again and
/// checked. Someone who sees two sealed values can therefore tell whether they are
/// equal: put something that differs, such as a counter, in data that must not be
/// compared.
///
/// # Panics
///
/// For more than 64 KiB of data.
///
/// # Cost
/// 200 gas and 15 for each 32 bytes of data.
pub fn encrypt(data: &[u8]) -> Vec<u8> {
    #[cfg(target_arch = "wasm32")]
    {
        let mut sealed = crate::alloc::vec![0u8; data.len() + SEAL_OVERHEAD];
        let answer = unsafe {
            host_shadow::host_shadow_encrypt(
                data.as_ptr(),
                data.len() as u32,
                sealed.as_mut_ptr(),
                sealed.len() as u32,
            )
        };
        if answer < 0 {
            panic!("encrypt: error {answer}");
        }
        sealed.truncate(answer as usize);
        sealed
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = data;
        panic_native_shadow_host("encrypt")
    }
}

/// Open data that this contract sealed with [`encrypt`]. `None` for anything else:
/// data another contract sealed, data that was changed, or data that was never
/// sealed. The manifest must declare `"storage:encrypted_read"`.
///
/// # Panics
///
/// For more than 64 KiB of data.
///
/// # Cost
/// 200 gas and 15 for each 32 bytes of data.
pub fn decrypt(data: &[u8]) -> Option<Vec<u8>> {
    #[cfg(target_arch = "wasm32")]
    {
        let mut opened = crate::alloc::vec![0u8; data.len()];
        let answer = unsafe {
            host_shadow::host_shadow_decrypt(
                data.as_ptr(),
                data.len() as u32,
                opened.as_mut_ptr(),
                opened.len() as u32,
            )
        };
        match answer {
            -1 => None,
            code if code < 0 => panic!("decrypt: error {code}"),
            length => {
                opened.truncate(length as usize);
                Some(opened)
            }
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = data;
        panic_native_shadow_host("decrypt")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_that_is_set_is_read_back() {
        assert_eq!(get("shadow_test_absent"), None);
        set("shadow_test_salary", &85000u64.to_le_bytes());
        assert_eq!(
            get("shadow_test_salary"),
            Some(85000u64.to_le_bytes().to_vec())
        );
        assert_eq!(
            storage::get(b"shadow_test_salary"),
            get("shadow_test_salary")
        );
    }
}
