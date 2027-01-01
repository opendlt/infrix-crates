//! Mission Control — a contract's own metrics.
//!
//! The node measures each contract it monitors: how often it is called, how many
//! of those calls fail, what they cost. A contract reads what was measured of
//! itself here, and never of another contract.
//!
//! A contract holds no floating-point number, so a share is a whole number of
//! parts per million: [`PARTS_PER_MILLION`] is all of it, 50,000 is 5%.
//!
//! A read answers `None` when the node has not measured the metric: nobody
//! registered the contract for monitoring, no measurement has been made since,
//! or, for a rate or an average, it has had no calls. That is not a zero.
//!
//! # Example
//! ```ignore
//! use infrix_sdk::mission;
//!
//! if mission::error_rate().map_or(false, |r| r > 50_000) {
//!     // more than 5% of calls fail: reduce the batch size
//! }
//! ```

/// The whole of a share: 100%.
pub const PARTS_PER_MILLION: u64 = 1_000_000;

#[cfg(target_arch = "wasm32")]
mod host_mission {
    #[link(wasm_import_module = "infrix")]
    extern "C" {
        pub fn env_mission_calls_total() -> i64;
        pub fn env_mission_error_rate() -> i64;
        pub fn env_mission_gas_avg() -> i64;
        pub fn env_mission_uptime() -> i64;
        pub fn env_mission_anomaly_score() -> i64;
        pub fn env_mission_slo_status(name_ptr: *const u8, name_len: u32) -> i64;
    }
}

/// `InvalidState`: the node has not measured the metric.
#[cfg(any(target_arch = "wasm32", test))]
const NOT_MEASURED: i64 = -11;

/// What a read's answer says: the value, or none when it was not measured.
#[cfg(any(target_arch = "wasm32", test))]
fn measured(function: &str, answer: i64) -> Option<u64> {
    match answer {
        NOT_MEASURED => None,
        code if code < 0 => panic!("{function}: error {code}"),
        value => Some(value as u64),
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn panic_native_mission_host(function: &str) -> ! {
    panic!("{function}: mission host functions are only available in the Infrix WASM runtime")
}

macro_rules! metric {
    ($(#[$doc:meta])* $name:ident, $import:ident) => {
        $(#[$doc])*
        pub fn $name() -> Option<u64> {
            #[cfg(target_arch = "wasm32")]
            {
                measured(stringify!($name), unsafe { host_mission::$import() })
            }
            #[cfg(not(target_arch = "wasm32"))]
            {
                panic_native_mission_host(stringify!($name))
            }
        }
    };
}

metric!(
    /// How many calls of this contract the node has measured.
    calls_total,
    env_mission_calls_total
);
metric!(
    /// The share of its calls that failed, in parts per million.
    error_rate,
    env_mission_error_rate
);
metric!(
    /// The average gas of a call, in whole gas units.
    gas_avg,
    env_mission_gas_avg
);
metric!(
    /// The share of the measured blocks that hold a call of this contract, in
    /// parts per million.
    uptime,
    env_mission_uptime
);
metric!(
    /// How far its recent behaviour is from its baseline, in parts per million.
    /// None until it has the history a score needs.
    anomaly_score,
    env_mission_anomaly_score
);

/// The contract's compliance with its named service-level objective, in parts
/// per million.
///
/// # Panics
///
/// Panics if the contract has no objective of that name.
pub fn slo_status(name: &str) -> Option<u64> {
    #[cfg(target_arch = "wasm32")]
    {
        measured("slo_status", unsafe {
            host_mission::env_mission_slo_status(name.as_ptr(), name.len() as u32)
        })
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = name;
        panic_native_mission_host("slo_status")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unmeasured_metric_is_none_and_never_a_zero() {
        assert_eq!(measured("error_rate", 0), Some(0));
        assert_eq!(measured("error_rate", 50_000), Some(50_000));
        assert_eq!(measured("error_rate", NOT_MEASURED), None);
    }

    #[test]
    #[should_panic(expected = "slo_status: error -1")]
    fn a_refused_read_stops_the_call() {
        measured("slo_status", -1);
    }

    #[test]
    #[should_panic(expected = "only available in the Infrix WASM runtime")]
    fn outside_a_node_no_metric_is_invented() {
        uptime();
    }
}
