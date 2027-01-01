//! Shape-Shifting Contracts — parameter access and shape query API.
//!
//! Shape-shifting contracts declare multiple named parameter configurations
//! (shapes) at deploy time. The runtime selects which shape is active based
//! on evolution rules evaluated each block. Contract code accesses the
//! current shape's parameters through the functions in this module.
//!
//! # Example
//!
//! ```ignore
//! use infrix_sdk::shapes;
//!
//! let ltv: u64 = shapes::param_u64("ltv_ratio");
//! let enabled: bool = shapes::param_bool("borrow_enabled");
//! let model: String = shapes::param_string("interest_model");
//! let current = shapes::current_shape();
//! ```
use crate::alloc::{string::String, vec::Vec};

#[cfg(target_arch = "wasm32")]
mod host_shapes {
    #[link(wasm_import_module = "infrix")]
    extern "C" {
        pub fn env_current_shape(result_ptr: *mut u8) -> i32;
        pub fn env_shape_param_u64(name_ptr: *const u8, name_len: u32) -> i64;
        pub fn env_shape_param_i64(name_ptr: *const u8, name_len: u32) -> i64;
        pub fn env_shape_param_bool(name_ptr: *const u8, name_len: u32) -> i32;
        pub fn env_shape_param_string(
            name_ptr: *const u8,
            name_len: u32,
            result_ptr: *mut u8,
        ) -> i32;
        pub fn env_shape_param_bytes(
            name_ptr: *const u8,
            name_len: u32,
            result_ptr: *mut u8,
        ) -> i32;
        pub fn env_shape_param_u128(name_ptr: *const u8, name_len: u32, result_ptr: *mut u8)
            -> i32;
        pub fn env_shape_active_since() -> i64;
        pub fn env_shape_time_in(name_ptr: *const u8, name_len: u32) -> i64;
        pub fn env_shape_history(count: i32, result_ptr: *mut u8) -> i32;
        pub fn env_shape_params(result_ptr: *mut u8) -> i32;
        pub fn env_shape_param_raw(name_ptr: *const u8, name_len: u32, result_ptr: *mut u8) -> i32;
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn panic_native_shape_host(function: &str, name: Option<&str>) -> ! {
    match name {
        Some(name) => panic!(
            "{function}({name}): shape host functions are only available in the Infrix WASM runtime"
        ),
        None => {
            panic!("{function}: shape host functions are only available in the Infrix WASM runtime")
        }
    }
}

/// Returns the name of the currently active shape.
///
/// # Panics
///
/// Panics if the contract is not shape-shifting enabled.
pub fn current_shape() -> String {
    #[cfg(target_arch = "wasm32")]
    {
        let mut buf = [0u8; 64];
        let len = unsafe { host_shapes::env_current_shape(buf.as_mut_ptr()) };
        if len < 0 {
            panic!("current_shape: shape-shifting not enabled");
        }
        String::from_utf8_lossy(&buf[..len as usize]).into_owned()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        panic_native_shape_host("current_shape", None)
    }
}

/// Returns a `u64` shape parameter by name.
///
/// # Panics
///
/// Panics if the parameter does not exist or is not a u64.
pub fn param_u64(name: &str) -> u64 {
    #[cfg(target_arch = "wasm32")]
    {
        let result = unsafe { host_shapes::env_shape_param_u64(name.as_ptr(), name.len() as u32) };
        if result < 0 {
            panic!("shape_param_u64({name}): error {result}");
        }
        result as u64
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        panic_native_shape_host("param_u64", Some(name))
    }
}

/// Returns an `i64` shape parameter by name.
pub fn param_i64(name: &str) -> i64 {
    #[cfg(target_arch = "wasm32")]
    {
        let result = unsafe { host_shapes::env_shape_param_i64(name.as_ptr(), name.len() as u32) };
        if result == i64::MIN {
            panic!("shape_param_i64({name}): error");
        }
        result
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        panic_native_shape_host("param_i64", Some(name))
    }
}

/// Returns a `bool` shape parameter by name.
pub fn param_bool(name: &str) -> bool {
    #[cfg(target_arch = "wasm32")]
    {
        let result = unsafe { host_shapes::env_shape_param_bool(name.as_ptr(), name.len() as u32) };
        if result < 0 {
            panic!("shape_param_bool({name}): error {result}");
        }
        result != 0
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        panic_native_shape_host("param_bool", Some(name))
    }
}

/// Returns a `String` shape parameter by name.
pub fn param_string(name: &str) -> String {
    #[cfg(target_arch = "wasm32")]
    {
        let mut buf = [0u8; 1024];
        let len = unsafe {
            host_shapes::env_shape_param_string(name.as_ptr(), name.len() as u32, buf.as_mut_ptr())
        };
        if len < 0 {
            panic!("shape_param_string({name}): error {len}");
        }
        String::from_utf8_lossy(&buf[..len as usize]).into_owned()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        panic_native_shape_host("param_string", Some(name))
    }
}

/// Returns a `bytes` shape parameter by name as a `Vec<u8>`.
pub fn param_bytes(name: &str) -> Vec<u8> {
    #[cfg(target_arch = "wasm32")]
    {
        let mut buf = [0u8; 4096];
        let len = unsafe {
            host_shapes::env_shape_param_bytes(name.as_ptr(), name.len() as u32, buf.as_mut_ptr())
        };
        if len < 0 {
            panic!("shape_param_bytes({name}): error {len}");
        }
        buf[..len as usize].to_vec()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        panic_native_shape_host("param_bytes", Some(name))
    }
}

/// Returns a `u128` shape parameter by name.
pub fn param_u128(name: &str) -> u128 {
    #[cfg(target_arch = "wasm32")]
    {
        let mut buf = [0u8; 16];
        let result = unsafe {
            host_shapes::env_shape_param_u128(name.as_ptr(), name.len() as u32, buf.as_mut_ptr())
        };
        if result < 0 {
            panic!("shape_param_u128({name}): error {result}");
        }
        u128::from_be_bytes(buf)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        panic_native_shape_host("param_u128", Some(name))
    }
}

/// The node's host buffer for env_shape_params and env_shape_param_raw: the host writes at most this many bytes of JSON.
const SHAPE_PARAMS_MAX: usize = 4096;

/// Returns one shape parameter of any type as JSON: `{"type":"u64_array","value":["1","2"]}`. A whole number is decimal
/// text, bytes are 0x-hex, and a list is a list of these.
///
/// # Panics
///
/// Panics if the active shape declares no such parameter, or if its JSON is longer than 4096 bytes.
pub fn param_json(name: &str) -> String {
    #[cfg(target_arch = "wasm32")]
    {
        let mut buf = [0u8; SHAPE_PARAMS_MAX];
        let len = unsafe {
            host_shapes::env_shape_param_raw(name.as_ptr(), name.len() as u32, buf.as_mut_ptr())
        };
        if len < 0 {
            panic!("shape_param_json({name}): error {len}");
        }
        String::from_utf8_lossy(&buf[..len as usize]).into_owned()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        panic_native_shape_host("param_json", Some(name))
    }
}

/// Returns every parameter of the active shape as one JSON object, name to value, each value written as
/// [`param_json`] writes it.
///
/// # Panics
///
/// Panics if the contract is not shape-shifting enabled, or if the JSON is longer than 4096 bytes: read each parameter by
/// its name then.
pub fn params_json() -> String {
    #[cfg(target_arch = "wasm32")]
    {
        let mut buf = [0u8; SHAPE_PARAMS_MAX];
        let len = unsafe { host_shapes::env_shape_params(buf.as_mut_ptr()) };
        if len < 0 {
            panic!("shape_params_json: error {len}");
        }
        String::from_utf8_lossy(&buf[..len as usize]).into_owned()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = SHAPE_PARAMS_MAX;
        panic_native_shape_host("params_json", None)
    }
}

/// Returns an `i128` shape parameter by name.
///
/// # Panics
///
/// Panics if the parameter does not exist or is not an i128.
pub fn param_i128(name: &str) -> i128 {
    match texts(&param_json(name), "i128").first() {
        Some(text) => number(name, text),
        None => panic!("param_i128({name}): not an i128"),
    }
}

/// Returns a `u64_array` shape parameter by name.
///
/// # Panics
///
/// Panics if the parameter does not exist or is not a u64_array.
pub fn param_u64_array(name: &str) -> Vec<u64> {
    list(name, "u64_array")
        .iter()
        .map(|text| number(name, text))
        .collect()
}

/// Returns a `u128_array` shape parameter by name.
///
/// # Panics
///
/// Panics if the parameter does not exist or is not a u128_array.
pub fn param_u128_array(name: &str) -> Vec<u128> {
    list(name, "u128_array")
        .iter()
        .map(|text| number(name, text))
        .collect()
}

/// Returns an `address_array` shape parameter by name.
///
/// # Panics
///
/// Panics if the parameter does not exist or is not an address_array.
pub fn param_address_array(name: &str) -> Vec<String> {
    list(name, "address_array")
}

fn number<T: core::str::FromStr>(name: &str, text: &str) -> T {
    match text.parse() {
        Ok(value) => value,
        Err(_) => panic!("shape parameter {name}: {text} is out of range"),
    }
}

fn list(name: &str, kind: &str) -> Vec<String> {
    let json = param_json(name);
    if !json.starts_with(&crate::alloc::format!("{{\"type\":\"{kind}\",\"value\":[")) {
        panic!("shape parameter {name}: not a {kind}");
    }
    texts(&json, kind)
}

/// The texts of the value in `{"type":"<kind>","value":...}`; none when the parameter is of another type.
fn texts(json: &str, kind: &str) -> Vec<String> {
    let mut out = Vec::new();
    let head = crate::alloc::format!("{{\"type\":\"{kind}\",\"value\":");
    let Some(value) = json.strip_prefix(head.as_str()) else {
        return out;
    };
    let mut text: Option<String> = None;
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        match (&mut text, c) {
            (None, '"') => text = Some(String::new()),
            (None, _) => {}
            (Some(_), '"') => out.extend(text.take()),
            (Some(t), '\\') => match chars.next() {
                Some('u') => {
                    let code = (0..4).fold(0, |n, _| {
                        n * 16 + chars.next().and_then(|h| h.to_digit(16)).unwrap_or(0)
                    });
                    t.push(char::from_u32(code).unwrap_or(char::REPLACEMENT_CHARACTER));
                }
                Some('n') => t.push('\n'),
                Some('r') => t.push('\r'),
                Some('t') => t.push('\t'),
                Some('b') => t.push('\u{8}'),
                Some('f') => t.push('\u{c}'),
                Some(escaped) => t.push(escaped),
                None => {}
            },
            (Some(t), c) => t.push(c),
        }
    }
    out
}

/// Returns the block height at which the current shape was activated.
pub fn active_since() -> u64 {
    #[cfg(target_arch = "wasm32")]
    {
        let result = unsafe { host_shapes::env_shape_active_since() };
        if result < 0 {
            panic!("shape_active_since: error {result}");
        }
        result as u64
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        panic_native_shape_host("active_since", None)
    }
}

/// Returns total blocks the contract has spent in the named shape.
pub fn time_in(shape_name: &str) -> u64 {
    #[cfg(target_arch = "wasm32")]
    {
        let result =
            unsafe { host_shapes::env_shape_time_in(shape_name.as_ptr(), shape_name.len() as u32) };
        if result < 0 {
            panic!("shape_time_in({shape_name}): error {result}");
        }
        result as u64
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        panic_native_shape_host("time_in", Some(shape_name))
    }
}

/// The node's host buffer for env_shape_history: the host writes at most this many bytes of JSON.
const SHAPE_HISTORY_MAX: usize = 4096;

/// Returns the contract's last `count` shape transitions as the JSON the host writes (an array of transition records, newest last),
/// backed by `env_shape_history`, which the node's executor exports (pkg/executor/wazero_infrix_shapes.go). The import was declared
/// here and never called, so no contract could read its own shape history (item 2c part 28aa).
///
/// # Panics
///
/// Panics if the contract is not shape-shifting enabled or the host refuses the read (a negative code, named).
pub fn history(count: u32) -> String {
    #[cfg(target_arch = "wasm32")]
    {
        let mut buf = [0u8; SHAPE_HISTORY_MAX];
        let len = unsafe { host_shapes::env_shape_history(count as i32, buf.as_mut_ptr()) };
        if len < 0 {
            panic!("shape_history({count}): error {len}");
        }
        String::from_utf8_lossy(&buf[..len as usize]).into_owned()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = (count, SHAPE_HISTORY_MAX);
        panic_native_shape_host("history", None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn native_shape_api_fails_closed_instead_of_returning_mock_values() {
        assert!(std::panic::catch_unwind(current_shape).is_err());
        assert!(std::panic::catch_unwind(|| history(5)).is_err());
        assert!(std::panic::catch_unwind(|| param_u64("ltv_ratio")).is_err());
        assert!(std::panic::catch_unwind(|| param_i64("delta")).is_err());
        assert!(std::panic::catch_unwind(|| param_bool("enabled")).is_err());
        assert!(std::panic::catch_unwind(|| param_string("model")).is_err());
        assert!(std::panic::catch_unwind(|| param_bytes("blob")).is_err());
        assert!(std::panic::catch_unwind(|| param_u128("limit")).is_err());
        assert!(std::panic::catch_unwind(|| param_json("tiers")).is_err());
        assert!(std::panic::catch_unwind(params_json).is_err());
        assert!(std::panic::catch_unwind(|| param_i128("drift")).is_err());
        assert!(std::panic::catch_unwind(|| param_u64_array("tiers")).is_err());
        assert!(std::panic::catch_unwind(|| param_u128_array("caps")).is_err());
        assert!(std::panic::catch_unwind(|| param_address_array("owners")).is_err());
        assert!(std::panic::catch_unwind(active_since).is_err());
        assert!(std::panic::catch_unwind(|| time_in("growth")).is_err());
    }

    #[test]
    fn the_hosts_json_is_read_as_the_values_it_writes() {
        let read = |json: &str, kind: &str| texts(json, kind);
        assert_eq!(read(r#"{"type":"i128","value":"-5"}"#, "i128"), ["-5"]);
        assert_eq!(
            read(r#"{"type":"u64_array","value":["10","20"]}"#, "u64_array"),
            ["10", "20"]
        );
        assert!(read(r#"{"type":"u64_array","value":[]}"#, "u64_array").is_empty());
        assert!(read(r#"{"type":"u64","value":"7"}"#, "i128").is_empty());
        assert_eq!(
            read(
                r#"{"type":"address_array","value":["acc://a.acme","b\"\\\u0041,"]}"#,
                "address_array"
            ),
            ["acc://a.acme", "b\"\\A,"]
        );
        assert_eq!(
            number::<i128>("drift", "-170141183460469231731687303715884105728"),
            i128::MIN
        );
        assert!(
            std::panic::catch_unwind(|| number::<u64>("tier", "18446744073709551616")).is_err()
        );
    }
}
