//! Governance access for Infrix smart contracts.
//!
//! # What a contract may and may not do
//!
//! **A contract may READ governance state, and may change it only by submitting a
//! CHILD INTENT.** A direct write inside an already-governed call would have no
//! plan, no approvals and no evidence of its own, so the platform serves none.
//!
//! * **Reads** ([`get_object`], [`query_objects`], [`has_capability`], [`has_role`],
//!   [`get_intent_status`], [`get_evidence`], [`credential_status`], ...) are bounded
//!   to what the calling contract may see, and object fields it holds no grant for
//!   come back redacted.
//! * **Writes** ([`create_object`], [`transition_object`], [`grant_capability`], and
//!   [`submit_intent`] for any other goal) submit a child intent and answer ITS id:
//!   the change happens when that intent has run its plan. Follow it with
//!   [`get_intent_status`].
//! * **Refused at compile time**, each with a message saying why: the two writes the
//!   platform has no typed form for ([`revoke_capability`], [`assign_role`]: use
//!   [`submit_intent`]), a trust profile read the platform does not serve
//!   ([`get_trust_profile`]) and one that cannot be bounded to the calling contract
//!   ([`evaluate_trust`]).
//!
//! Each function names the manifest capability it needs. infrix-core's
//! TestHostImportParity holds this crate to every import the platform serves.

#[cfg(feature = "alloc")]
use alloc::{string::String, vec};

#[cfg(feature = "alloc")]
use alloc::vec::Vec;

use crate::host;
use infrix_types::Error;

const MAX_OUTPUT_SIZE: usize = 65536;

// =============================================================================
// The two refusals, as compile-time diagnostics
// =============================================================================

mod refusal_seal {
    // Keep the marker traits below unimplementable outside this crate. A public
    // empty marker trait is only an advisory: a contract can implement it for a
    // local type and walk straight through the diagnostic-only API. The private
    // supertrait makes the boundary a compiler-enforced refusal instead.
    pub trait Sealed {}
}

/// Refuses a DIRECT governance mutation at compile time.
///
/// Deliberately has no implementations. A call site naming it gets the message
/// below rather than a link failure at deploy — which is what these functions
/// produced before 2026-09-05.
#[diagnostic::on_unimplemented(
    message = "a contract may not mutate governed state DIRECTLY",
    label = "refused: use governance::submit_intent, which runs the full spine",
    note = "A DIRECT mutation would be a governance act with no plan, no approvals and no evidence of its own, so the platform refuses it (pkg/executor/wazero_infrix_module.go).",
    note = "create_object, transition_object and grant_capability submit it for you; for any other goal use governance::submit_intent. A CHILD INTENT runs the full Intent -> Plan -> Approval -> Execution -> Outcome -> Evidence -> Anchor spine, so it has all three. Declare the \"intent:submit\" capability in your contract manifest.",
    note = "Reads are allowed too: governance::get_object, governance::query_objects, governance::has_capability."
)]
pub trait AContractMayNotInitiateGovernance: refusal_seal::Sealed {}

/// Refuses a governance READ the platform does not yet export.
///
/// Separate from [`AContractMayNotInitiateGovernance`] on purpose: doctrine
/// ALLOWS these, and the platform has simply never served them. Telling an
/// author they may not do something they may is a different lie from telling
/// them it is unavailable.
#[diagnostic::on_unimplemented(
    message = "this governance read is permitted but the platform does not serve it yet",
    label = "not implemented — this is a gap, not a prohibition",
    note = "A contract MAY read governance state; the platform's \"infrix\" host module exports no import for this one.",
    note = "Served reads: get_object, query_objects, capability_grants, has_capability, has_role, get_intent_status, get_evidence, credential_status, verify_credential, evaluate_policy, approvals_satisfied.",
    note = "Tracked as matrix row A.ABI.GOVERNANCE.CONTRACTREADS."
)]
pub trait ThePlatformDoesNotServeThisRead: refusal_seal::Sealed {}

/// Refuses a read whose SUBSTRATE EXISTS but whose only available shape cannot
/// be bounded to the calling contract.
///
/// A third class, and it earns its place: "you may not", "not yet" and "not in
/// this shape" send an implementer to three different places. The last one is
/// the dangerous one, because the substrate is right there and adding the
/// obvious signature would open a disclosure hole.
#[diagnostic::on_unimplemented(
    message = "this governance read cannot be served in a shape that is safe",
    label = "the substrate exists; the signature does not",
    note = "Measured 2026-09-05: the platform's trust check takes an ARBITRARY profile ref and looks it up in the whole trust registry, so a contract naming one could probe any profile's existence and state.",
    note = "There is no bounded no-argument form either: ExecutionContext.TrustProfiles is an append-only AUDIT LOG of what plugins recorded relying on (empty on a plain contract call), and the step's own TrustProfileRef is a local in the plan executor that never reaches the execution context.",
    note = "Serving this needs a bounded question first — the step's own trust ref carried on the execution context — not a parameter the host cannot check. Tracked as matrix row A.ABI.GOVERNANCE.TRUSTREAD."
)]
pub trait ThisReadCannotBeBoundedToTheCallingContract: refusal_seal::Sealed {}

// =============================================================================
// Served: reads the platform really answers
// =============================================================================

/// Get a governed object by type and ID.
///
/// Returns the object as JSON bytes. **Disclosure-gated**: the contract is the
/// actor and the purpose is "operational", so fields the contract holds no
/// disclosure grant for come back redacted. That is the honest answer, not a
/// failure — a contract sees what it is entitled to see.
///
/// Backed by `host_object_read`, which the platform serves.
pub fn get_object(obj_type: &str, id: &str) -> Result<Vec<u8>, Error> {
    let type_bytes = obj_type.as_bytes();
    let id_bytes = id.as_bytes();
    let mut output = vec![0u8; MAX_OUTPUT_SIZE];
    let len = unsafe {
        host::host_object_read(
            type_bytes.as_ptr(),
            type_bytes.len() as u32,
            id_bytes.as_ptr(),
            id_bytes.len() as u32,
            output.as_mut_ptr(),
        )
    };
    if len < 0 {
        return Err(Error::GovernanceError);
    }
    output.truncate(len as usize);
    Ok(output)
}

/// Query governed objects of a type, with an optional JSON filter.
///
/// Each object is per-actor disclosure-redacted, as [`get_object`] is. Backed by
/// `host_object_query`, which the platform serves — it had no wrapper here at
/// all, so a capability the platform offered was unreachable from Rust.
pub fn query_objects(obj_type: &str, filter_json: &[u8]) -> Result<Vec<u8>, Error> {
    let type_bytes = obj_type.as_bytes();
    let mut output = vec![0u8; MAX_OUTPUT_SIZE];
    let len = unsafe {
        host::host_object_query(
            type_bytes.as_ptr(),
            type_bytes.len() as u32,
            filter_json.as_ptr(),
            filter_json.len() as u32,
            output.as_mut_ptr(),
        )
    };
    if len < 0 {
        return Err(Error::GovernanceError);
    }
    output.truncate(len as usize);
    Ok(output)
}

/// The capability grants an identity holds, as JSON.
///
/// Backed by `host_capability_query`, which the platform serves.
pub fn capability_grants(identity: &str) -> Result<Vec<u8>, Error> {
    let id_bytes = identity.as_bytes();
    let mut output = vec![0u8; MAX_OUTPUT_SIZE];
    let len = unsafe {
        host::host_capability_query(
            id_bytes.as_ptr(),
            id_bytes.len() as u32,
            output.as_mut_ptr(),
        )
    };
    if len < 0 {
        return Err(Error::GovernanceError);
    }
    output.truncate(len as usize);
    Ok(output)
}

/// Whether an identity holds a capability through an active, unexpired,
/// UNCONDITIONAL grant in scope for this contract. An empty identity is the caller.
///
/// A grant carrying a condition is not counted: its condition is judged when the
/// capability is exercised. Any answer but a definite yes is false. Needs
/// `"capability:read"`.
pub fn has_capability(identity: &str, capability: &str) -> bool {
    let answer = unsafe {
        host::host_governance_has_capability(
            identity.as_ptr(),
            identity.len() as u32,
            capability.as_ptr(),
            capability.len() as u32,
        )
    };
    answer == 1
}

/// Whether an identity holds a role now. An empty identity is the caller. Any answer
/// but a definite yes is false. Needs `"role:read"`.
pub fn has_role(identity: &str, role: &str) -> bool {
    let answer = unsafe {
        host::host_governance_has_role(
            identity.as_ptr(),
            identity.len() as u32,
            role.as_ptr(),
            role.len() as u32,
        )
    };
    answer == 1
}

/// The status word ("executing", "completed", "failed", ...) of an intent this
/// contract submitted or is executing under. Any other intent is refused, whether or
/// not it exists. Needs `"intent:read"`.
pub fn get_intent_status(intent_id: &str) -> Result<String, Error> {
    let mut out = vec![0u8; MAX_INTENT_ID_SIZE];
    let len = unsafe {
        host::host_governance_get_intent_status(
            intent_id.as_ptr(),
            intent_id.len() as u32,
            out.as_mut_ptr(),
            MAX_INTENT_ID_SIZE as u32,
        )
    };
    text_answer(len, out)
}

/// The evidence bundle of an intent this contract submitted or is executing under, as
/// JSON in the redacted form an operational reader gets. It is sealed when the intent
/// has finished; until then this is refused. Needs `"evidence:read"`.
pub fn get_evidence(intent_id: &str) -> Result<Vec<u8>, Error> {
    let mut out = vec![0u8; MAX_OUTPUT_SIZE];
    let len = unsafe {
        host::host_governance_get_evidence(
            intent_id.as_ptr(),
            intent_id.len() as u32,
            out.as_mut_ptr(),
            MAX_OUTPUT_SIZE as u32,
        )
    };
    bytes_answer(len, out)
}

/// A credential's state ("active", "revoked", ...), or None when there is no such
/// credential. Needs `"credential:verify"`.
pub fn credential_status(credential_id: &str) -> Option<String> {
    let mut out = vec![0u8; MAX_INTENT_ID_SIZE];
    let len = unsafe {
        host::host_credential_status(
            credential_id.as_ptr(),
            credential_id.len() as u32,
            out.as_mut_ptr(),
        )
    };
    text_answer(len, out).ok()
}

/// Whether a credential is of `required_type` and not revoked, as JSON: `valid`,
/// `credentialId`, `credentialType`, `state` and, when it is not valid, `reason`. Needs
/// `"credential:verify"`.
pub fn verify_credential(credential_id: &str, required_type: &str) -> Result<Vec<u8>, Error> {
    let mut out = vec![0u8; MAX_OUTPUT_SIZE];
    let len = unsafe {
        host::host_verify_credential(
            credential_id.as_ptr(),
            credential_id.len() as u32,
            required_type.as_ptr(),
            required_type.len() as u32,
            out.as_mut_ptr(),
        )
    };
    bytes_answer(len, out)
}

/// Continue only when the approvals that authorised THIS execution include at least
/// `threshold` distinct approvers in `role` (any role when it is empty) and are still
/// valid; otherwise `Error::ApprovalRequired`.
///
/// It opens no approval and suspends nothing: approvals are collected before a step
/// runs. Needs `"approval:read"`.
pub fn require_approval(role: &str, threshold: u32) -> Result<(), Error> {
    let answer = unsafe {
        host::host_governance_require_approval(role.as_ptr(), role.len() as u32, threshold)
    };
    match answer {
        1 => Ok(()),
        0 => Err(Error::ApprovalRequired),
        code => Err(Error::from_result_code(code).unwrap_or(Error::GovernanceError)),
    }
}

/// The bytes the host wrote, or the error its negative answer names.
fn bytes_answer(len: i32, mut out: Vec<u8>) -> Result<Vec<u8>, Error> {
    if len < 0 {
        return Err(Error::from_result_code(len).unwrap_or(Error::GovernanceError));
    }
    out.truncate(len as usize);
    Ok(out)
}

fn text_answer(len: i32, out: Vec<u8>) -> Result<String, Error> {
    String::from_utf8(bytes_answer(len, out)?).map_err(|_| Error::DecodingError)
}

// =============================================================================
// Writes: child intents
// =============================================================================

/// Create a governed object, as a CHILD INTENT (OBJECT_CREATE): answers the child
/// intent's id. `fields_json` is the object's fields as a JSON object. Needs
/// `"intent:submit"`, `"object:create"` and an object scope with write access to the type.
pub fn create_object(obj_type: &str, fields_json: &[u8]) -> Result<String, Error> {
    let mut out = vec![0u8; MAX_INTENT_ID_SIZE];
    let len = unsafe {
        host::host_governance_create_object(
            obj_type.as_ptr(),
            obj_type.len() as u32,
            fields_json.as_ptr(),
            fields_json.len() as u32,
            out.as_mut_ptr(),
            MAX_INTENT_ID_SIZE as u32,
        )
    };
    text_answer(len, out)
}

/// Move a governed object to a new state, as a CHILD INTENT (OBJECT_TRANSITION):
/// answers the child intent's id. Needs `"intent:submit"`, `"object:mutate"` and an
/// object scope with write access to the type.
pub fn transition_object(obj_type: &str, id: &str, new_state: &str) -> Result<String, Error> {
    let mut out = vec![0u8; MAX_INTENT_ID_SIZE];
    let len = unsafe {
        host::host_governance_transition_object(
            obj_type.as_ptr(),
            obj_type.len() as u32,
            id.as_ptr(),
            id.len() as u32,
            new_state.as_ptr(),
            new_state.len() as u32,
            out.as_mut_ptr(),
            MAX_INTENT_ID_SIZE as u32,
        )
    };
    text_answer(len, out)
}

/// Grant capabilities, as a CHILD INTENT (CAPABILITY_GRANT): answers the child intent's
/// id. `target_scope` is the contract the grant is scoped to, or empty;
/// `workflow_stage_scope` a stage name or `"*"`; `purpose` one of audit, compliance,
/// operational, investigation, counterparty. Needs `"intent:submit"`,
/// `"capability:grant"` and write scope on `capability_grant`.
pub fn grant_capability(
    grantee: &str,
    capabilities: &[&str],
    target_scope: &str,
    workflow_stage_scope: &str,
    purpose: &str,
) -> Result<String, Error> {
    let caps = capabilities.join(",");
    let mut out = vec![0u8; MAX_INTENT_ID_SIZE];
    let len = unsafe {
        host::host_governance_grant_capability(
            grantee.as_ptr(),
            grantee.len() as u32,
            caps.as_ptr(),
            caps.len() as u32,
            target_scope.as_ptr(),
            target_scope.len() as u32,
            workflow_stage_scope.as_ptr(),
            workflow_stage_scope.len() as u32,
            purpose.as_ptr(),
            purpose.len() as u32,
            out.as_mut_ptr(),
            MAX_INTENT_ID_SIZE as u32,
        )
    };
    text_answer(len, out)
}

// =============================================================================
// Any other goal, and the writes with no typed form
// =============================================================================
//
// Each of these keeps the name and the shape an author would reach for, so the
// error lands on the line they wrote. The bound is what refuses it.

/// The goal type of the child intent `serialize_call_goal` describes, and the
/// one the `#[governed]` expansion submits. A named constant so the expansion and
/// the tests that check it name the same goal.
pub const CALL_GOAL_TYPE: &str = "CONTRACT_CALL";

/// Serialize the parameter map for a `CONTRACT_CALL` child intent.
///
/// The node's CONTRACT_CALL declaration requires exactly two keys: `contract`
/// (the callee) and `function` (the exported function to call). This wrote the
/// second as `method`, a key nothing reads, so every call goal built here was
/// refused at admission with `missing required param "function"` — and the
/// crate's own unit test asserted `method`, which pinned the defect instead of
/// catching it. The vendored `goal-vocabulary.json` is now the reference both the
/// tests and infrix-core's fence hold this output to.
///
/// Both values are JSON-escaped: a name or address carrying a quote or a
/// backslash stays data and cannot end the string or add a key.
///
/// Pure: builds bytes and calls nothing. Kept because the `#[governed]` macro
/// expansion uses it to describe a goal an INTENT then carries — which is the
/// supported path, and the one the refusals below point at.
pub fn serialize_call_goal(contract_address: &str, function_name: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(contract_address.len() + function_name.len() + 48);
    out.extend_from_slice(b"{\"contract\":");
    push_json_string(&mut out, contract_address);
    out.extend_from_slice(b",\"function\":");
    push_json_string(&mut out, function_name);
    out.push(b'}');
    out
}

/// Appends `s` as a JSON string literal (RFC 8259 escaping).
pub(crate) fn push_json_string(out: &mut Vec<u8>, s: &str) {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    out.push(b'"');
    for c in s.chars() {
        match c {
            '"' => out.extend_from_slice(b"\\\""),
            '\\' => out.extend_from_slice(b"\\\\"),
            c if (c as u32) < 0x20 => {
                out.extend_from_slice(b"\\u00");
                out.push(HEX[((c as usize) >> 4) & 0xf]);
                out.push(HEX[(c as usize) & 0xf]);
            }
            c => {
                let mut buf = [0u8; 4];
                out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
            }
        }
    }
    out.push(b'"');
}

/// Submit a CHILD INTENT — the one way a contract may initiate governance.
///
/// The child runs the full Intent -> Plan -> Approval -> Execution -> Outcome ->
/// Evidence -> Anchor spine, so it carries its own plan, its own approvals and
/// its own evidence. That is exactly what a direct mutation lacks, and exactly
/// why the direct mutations below are refused while this is not.
///
/// `goal_type` is the canonical wire string (for example `"OBJECT_CREATE"`,
/// `"ROLE_ASSIGN"`, `"SETTLEMENT"`); `params_json` is the goal's parameter map.
/// Returns the child intent's id.
///
/// The contract's manifest must declare the `"intent:submit"` capability. Without
/// it the call is refused — declared, not assumed.
///
/// Backed by `host_intent_submit`. Until 2026-09-05 the platform exported this
/// only in the legacy "intent" module, which a contract built with this SDK does
/// not import, so the one write path the doctrine mandates was unreachable.
pub fn submit_intent(goal_type: &str, params_json: &[u8]) -> Result<String, Error> {
    let goal_bytes = goal_type.as_bytes();
    let mut out = vec![0u8; MAX_INTENT_ID_SIZE];
    let len = unsafe {
        host::host_intent_submit(
            goal_bytes.as_ptr(),
            goal_bytes.len() as u32,
            params_json.as_ptr(),
            params_json.len() as u32,
            out.as_mut_ptr(),
            MAX_INTENT_ID_SIZE as u32,
        )
    };
    if len < 0 {
        return Err(Error::from_result_code(len).unwrap_or(Error::GovernanceError));
    }
    out.truncate(len as usize);
    match String::from_utf8(out) {
        Ok(id) => Ok(id),
        Err(_) => Err(Error::DecodingError),
    }
}

/// An intent id is a bounded identifier; this is the buffer the host writes it
/// into. A larger id is refused with `BufferTooSmall` rather than truncated,
/// because a truncated intent id names a different intent, or none.
const MAX_INTENT_ID_SIZE: usize = 512;

/// Revoke a capability grant. **Refused**: see [`AContractMayNotInitiateGovernance`].
pub fn revoke_capability(_grant_id: impl AContractMayNotInitiateGovernance) -> Result<(), Error> {
    Err(Error::GovernanceError)
}

/// Assign a role. **Refused**: see [`AContractMayNotInitiateGovernance`].
pub fn assign_role(
    _identity: &str,
    _role: &str,
    _scope: impl AContractMayNotInitiateGovernance,
) -> Result<String, Error> {
    Err(Error::GovernanceError)
}

// =============================================================================
// Permitted but not served: reads the platform does not export yet
// =============================================================================

/// Whether the approvals backing THE PLAN THIS CONTRACT IS EXECUTING UNDER are
/// still valid.
///
/// # Why it takes no plan id
///
/// This replaces `check_approval(plan_id)`, whose parameter was wrong twice
/// over. A contract can only truthfully be told about its own authorising
/// context — naming another plan would be the same disclosure problem
/// [`evaluate_policy`] answers by pinning the scope. And there was nothing
/// narrower to ask for anyway: the platform's freshness check re-verifies every
/// approval backing the CURRENT PLAN, and the stage identifier it accepts
/// appears only in its error message.
///
/// # What it is for
///
/// The platform runs this same check before every plan step, so a contract that
/// is running has just seen it pass. The value is WITHIN a step: an approval can
/// be revoked while a long step runs, and a contract about to do something
/// irreversible can re-ask rather than assume. It is not a way to notice a
/// denial that would otherwise be missed — execution would halt at the next step
/// boundary regardless.
///
/// # Three answers, not two
///
/// `Ok(true)` satisfied, `Ok(false)` NOT satisfied — the plan's authority is no
/// longer live — and `Err` when the question could not be answered at all. A
/// contract that collapsed the last two would read an unwired node as a revoked
/// approval; one that collapsed them the other way would read a failed lookup as
/// permission.
///
/// The contract's manifest must declare the `"approval:read"` capability.
pub fn approvals_satisfied() -> Result<bool, Error> {
    let r = unsafe { host::host_approvals_satisfied() };
    if r < 0 {
        return Err(Error::from_result_code(r).unwrap_or(Error::GovernanceError));
    }
    Ok(r == 1)
}

/// Read a trust profile. **Not served**.
pub fn get_trust_profile(
    _profile_id: impl ThePlatformDoesNotServeThisRead,
) -> Result<Vec<u8>, Error> {
    Err(Error::GovernanceError)
}

/// Evaluate a trust profile. **Refused as unboundable** — see
/// [`ThisReadCannotBeBoundedToTheCallingContract`].
///
/// Not "not yet". The substrate exists: `RuntimeTrustCheck` would answer this
/// today. What does not exist is a way to stop a contract naming a profile it
/// has no standing to ask about — the check looks up whatever ref it is given,
/// against the whole registry.
///
/// The two candidate bounds were measured and neither holds. `TrustProfiles` on
/// the execution context is an append-only audit log of what plugins recorded
/// relying on, written only on the bridge / arbitration / external paths, so on
/// a plain contract call it is EMPTY — a no-argument function over it would
/// answer "satisfied" meaning "I relied on nothing", which is worse than absent.
/// And the step's own `TrustProfileRef` is a local variable in the plan
/// executor's loop; it is never stored where a contract could reach it.
///
/// The fix is not to add the parameter. It is to carry the step's own trust ref
/// on the execution context, at which point `trust_satisfied()` takes no
/// argument and is bounded the way [`approvals_satisfied`] is.
pub fn evaluate_trust(
    _profile_id: impl ThisReadCannotBeBoundedToTheCallingContract,
) -> Result<Vec<u8>, Error> {
    Err(Error::GovernanceError)
}

/// Ask the policy registry for a decision about THIS CONTRACT'S OWN scope.
///
/// Returns the decision as JSON: `allowed`, `effect`, `matchedRule`, `stratum`
/// and `auditMsg`. The evaluation TRACE is withheld — a contract acting on a
/// decision needs the verdict and the reason, not the engine's internals.
///
/// # Why it takes a policy type and nothing else
///
/// The signature used to be `evaluate_policy(scope, op_type, operands_json)`,
/// and both of the parameters it has lost were ones a contract must not supply.
///
/// * **The scope** is pinned to the calling contract by the host. A contract
///   that could name any scope would be able to probe policy it has no standing
///   to see, one decision at a time.
/// * **The operands** are not data at all. `policy::EvalContext` is an interface
///   that resolves `actor::role`, `actor::has_key`, `approval::has` and the rest
///   against the live execution. A contract supplying them would be supplying
///   ANSWERS rather than a question — it could tell the policy engine it holds a
///   role it does not.
///
/// The contract's manifest must declare the `"policy:evaluate"` capability.
///
/// A failed read is an `Err`, and it is NOT the same as a denial: a denial is an
/// `Ok` whose `allowed` is false. A contract that conflates them treats "I could
/// not find out" as "no", which is safe, or as "yes", which is not.
pub fn evaluate_policy(policy_type: &str) -> Result<Vec<u8>, Error> {
    let type_bytes = policy_type.as_bytes();
    let mut output = vec![0u8; MAX_OUTPUT_SIZE];
    let len = unsafe {
        host::host_policy_evaluate(
            type_bytes.as_ptr(),
            type_bytes.len() as u32,
            output.as_mut_ptr(),
        )
    };
    if len < 0 {
        return Err(Error::from_result_code(len).unwrap_or(Error::GovernanceError));
    }
    output.truncate(len as usize);
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Matrix row A.ABI.GOVERNANCE.CONTRACTREADS.

    /// Off-chain (no host), the read fails and `has_capability` must answer
    /// FALSE. A contract must never treat "I could not find out" as "yes".
    #[test]
    fn test_a_failed_read_answers_false() {
        assert!(
            !has_capability("acc://alice.acme", "storage:read"),
            "a capability read that FAILED answered true; fail-closed is the only safe reading"
        );
        assert!(!has_role("acc://alice.acme", "admin"));
        assert!(require_approval("owner", 1).is_err());
        assert!(credential_status("cred-1").is_none());
        assert!(!crate::crypto::zkp_verify(b"{}"));
    }

    /// The refused wrappers still return an error when reached from host code,
    /// where the compile-time bound does not apply. Belt and braces: the
    /// diagnostic stops a contract, and the value stops anything else.
    #[test]
    fn test_the_refused_writes_return_an_error() {
        struct Anything;
        impl refusal_seal::Sealed for Anything {}
        impl AContractMayNotInitiateGovernance for Anything {}
        impl ThePlatformDoesNotServeThisRead for Anything {}
        struct Unbounded;
        impl refusal_seal::Sealed for Unbounded {}
        impl ThisReadCannotBeBoundedToTheCallingContract for Unbounded {}
        assert!(revoke_capability(Anything).is_err());
        assert!(assign_role("acc://a.acme", "owner", Anything).is_err());
        assert!(get_trust_profile(Anything).is_err());
        assert!(evaluate_trust(Unbounded).is_err());
    }

    /// serialize_call_goal is pure — it builds bytes and calls nothing — which
    /// is why it survives as ordinary API while the writes do not.
    #[test]
    fn test_serialize_call_goal_is_pure_and_well_formed() {
        let out = serialize_call_goal("acc://alice.acme/token", "transfer");
        let s = core::str::from_utf8(&out).expect("utf-8");
        assert!(
            !s.contains("goal_type"),
            "the goal type is a separate host argument, not a duplicate parameter"
        );
        assert!(s.contains("acc://alice.acme/token"));
        // The node's CONTRACT_CALL key is `function`. This asserted `"method"`
        // until the key was measured against the node's declaration: it pinned a
        // key nothing reads (see wire_shape_tests for the check against the node).
        assert!(s.contains("\"function\":\"transfer\""));
        assert!(!s.contains("\"method\""));
    }

    #[test]
    fn test_governed_macro_submits_outside_a_governed_context() {
        use core::sync::atomic::{AtomicBool, Ordering};

        static BODY_RAN: AtomicBool = AtomicBool::new(false);

        #[crate::governed]
        fn child_intent_only() -> Result<(), Error> {
            BODY_RAN.store(true, Ordering::SeqCst);
            Ok(())
        }

        crate::host::set_governed_context_for_test(false);
        BODY_RAN.store(false, Ordering::SeqCst);
        assert!(
            child_intent_only().is_err(),
            "the native host refuses child-intent submission, so this call must not execute the body"
        );
        assert!(
            !BODY_RAN.load(Ordering::SeqCst),
            "an outside #[governed] call executed its body instead of submitting a child intent"
        );

        crate::host::set_governed_context_for_test(true);
        child_intent_only().expect("a governed call executes its body");
        assert!(BODY_RAN.load(Ordering::SeqCst));
        crate::host::set_governed_context_for_test(false);
    }
}

// =============================================================================
// Wire shape: what the SDK emits for a call goal, checked against the node
// =============================================================================

#[cfg(all(test, feature = "std"))]
mod wire_shape_tests {
    use super::*;
    use serde_json::{json, Value};

    /// The node's declaration for a goal, from the vendored `goal-vocabulary.json`
    /// (generated by infrix-core from the code its admission path runs).
    fn declaration(goal: &str) -> Option<Value> {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../goal-vocabulary.json");
        let raw = std::fs::read_to_string(path)
            .unwrap_or_else(|e| panic!("cannot read the vendored goal vocabulary {path}: {e}"));
        let doc: Value = serde_json::from_str(&raw).expect("goal-vocabulary.json is valid JSON");
        doc["goals"]
            .as_array()
            .expect("goals is a list")
            .iter()
            .find(|g| g["goal"] == goal)
            .cloned()
    }

    /// A key carries a value: present, not null, not a blank string. Mirrors the
    /// node's `FieldPresent` (pkg/intent/goal_params.go).
    fn present(params: &Value, key: &str) -> bool {
        match params.get(key) {
            None | Some(Value::Null) => false,
            Some(Value::String(s)) => !s.trim().is_empty(),
            Some(_) => true,
        }
    }

    /// Problems with `params` as the customParams of `goal`, against the node's
    /// declaration: every required group satisfied, no key the node refuses.
    fn shape_problems(goal: &str, params: &Value) -> Vec<String> {
        let Some(decl) = declaration(goal) else {
            return vec![format!("{goal} is not a goal the node accepts")];
        };
        let mut problems = Vec::new();
        for group in decl["required"].as_array().expect("required is a list") {
            let alts: Vec<&str> = group
                .as_array()
                .expect("a group is a list")
                .iter()
                .map(|a| a.as_str().expect("an alternative is a string"))
                .collect();
            let ok = alts
                .iter()
                .any(|alt| alt.split('+').all(|k| present(params, k)));
            if !ok {
                problems.push(format!(
                    "{goal}: missing required param {}",
                    if alts.len() == 1 {
                        format!("{:?}", alts[0])
                    } else {
                        format!("one of {}", alts.join(" | "))
                    }
                ));
            }
        }
        for refused in decl["refusedKeys"]
            .as_array()
            .expect("refusedKeys is a list")
        {
            let key = refused.as_str().expect("a refused key is a string");
            if params.get(key).is_some() {
                problems.push(format!("{goal}: the node refuses the key {key:?} by name"));
            }
        }
        problems
    }

    #[test]
    fn test_the_shape_check_is_not_blind() {
        // The defect this SDK shipped: the call target under "method".
        let misnamed = json!({"contract": "acc://a.acme/c", "method": "go"});
        let problems = shape_problems("CONTRACT_CALL", &misnamed);
        assert!(
            problems.iter().any(|p| p.contains("\"function\"")),
            "a call goal naming its target `method` was not flagged: {problems:?}"
        );
        assert!(!shape_problems("CONTRACT_CALL", &json!({})).is_empty());
        assert!(
            !shape_problems("CONTRACT_CALL", &json!({"contract": "  ", "function": "f"}))
                .is_empty()
        );
        assert!(shape_problems("SEND_TOKENS", &json!({}))
            .iter()
            .any(|p| p.contains("not a goal")));
        assert!(!shape_problems(
            "WORKFLOW_START",
            &json!({"definitionId": "d", "workflowId": "w"})
        )
        .is_empty());
        // The correct shape is not flagged, so the cases above prove something.
        assert!(shape_problems(
            "CONTRACT_CALL",
            &json!({"contract": "acc://a.acme/c", "function": "go"})
        )
        .is_empty());
    }

    #[test]
    fn test_call_goal_satisfies_the_nodes_contract_call_declaration() {
        let out = serialize_call_goal("acc://alice.acme/token", "transfer");
        let params: Value = serde_json::from_slice(&out).expect("the parameter map is valid JSON");
        let problems = shape_problems(CALL_GOAL_TYPE, &params);
        assert!(
            problems.is_empty(),
            "serialize_call_goal emits a CONTRACT_CALL the node refuses at admission: {problems:?}"
        );
        assert_eq!(params["contract"], "acc://alice.acme/token");
        assert_eq!(params["function"], "transfer");
        assert!(
            params.get("method").is_none(),
            "the node's key is `function`; `method` is read by nothing"
        );
    }

    #[test]
    fn test_call_goal_escapes_json_metacharacters() {
        // A name or address carrying JSON syntax must stay DATA: it must not end
        // the string, add a key, or produce invalid JSON.
        let contract = "acc://a.acme/\"x\\y";
        let function = "f\"\n,\"contract\":\"evil";
        let out = serialize_call_goal(contract, function);
        let params: Value =
            serde_json::from_slice(&out).expect("the parameter map must stay valid JSON");
        assert_eq!(params["contract"], contract);
        assert_eq!(params["function"], function);
        assert_eq!(
            params.as_object().expect("an object").len(),
            2,
            "an injected key appeared"
        );
    }

    /// The goals l0::mint, l0::burn and l0::add_credits submit.
    fn ledger_act_emissions() -> Vec<Value> {
        let at = |s: &str| crate::Address::from_str(s).expect("a URL");
        // above 2^128, so an amount written in hexadecimal would show here
        let big = crate::U256 { high: 1, low: 5 };
        let _ = crate::host::last_intent_submission_for_test();
        let mut out = Vec::new();
        let mut record = |helper: &str, answer: Result<String, Error>| {
            assert!(answer.is_err(), "the native host refuses child-intent submission");
            let (goal, params) = crate::host::last_intent_submission_for_test()
                .unwrap_or_else(|| panic!("{helper} handed nothing to the host"));
            let params: Value = serde_json::from_slice(&params).expect("valid JSON");
            assert!(shape_problems(&goal, &params).is_empty(), "{helper}: {params}");
            out.push(json!({"sdk": "rust", "helper": helper, "goal": {"type": goal, "customParams": params}}));
        };
        record("l0::mint", crate::l0::mint(&at("acc://a.acme/token"), &at("acc://b.acme/tokens"), &big));
        record("l0::burn", crate::l0::burn(&at("acc://a.acme/tokens"), &crate::U256::from(25u64)));
        record("l0::add_credits", crate::l0::add_credits(&at("acc://a.acme/tokens"), &at("acc://a.acme/book/1"), 500));
        out
    }

    #[test]
    fn test_ledger_acts_write_a_decimal_amount() {
        let all = ledger_act_emissions();
        assert_eq!(all[0]["goal"]["customParams"]["params"]["amount"], "340282366920938463463374607431768211461");
        assert_eq!(all[1]["goal"]["customParams"]["params"]["amount"], "25");
        assert_eq!(all[2]["goal"]["customParams"]["params"]["credits"], "500");
    }

    #[test]
    fn test_governed_macro_emits_a_call_goal_the_node_accepts() {
        #[crate::governed]
        fn settle_up() -> Result<(), Error> {
            Ok(())
        }

        crate::host::set_governed_context_for_test(false);
        crate::host::set_self_address_for_test("acc://alice.acme/ledger");
        let _ = crate::host::last_intent_submission_for_test();
        assert!(
            settle_up().is_err(),
            "the native host refuses child-intent submission"
        );
        let (goal, params_bytes) = crate::host::last_intent_submission_for_test()
            .expect("the #[governed] expansion handed nothing to the host");
        crate::host::set_self_address_for_test("");

        assert_eq!(
            goal, CALL_GOAL_TYPE,
            "the expansion submits a different goal than it is checked as"
        );
        let params: Value =
            serde_json::from_slice(&params_bytes).expect("the parameter map is valid JSON");
        let problems = shape_problems(&goal, &params);
        assert!(
            problems.is_empty(),
            "the #[governed] expansion submits a goal the node refuses at admission: {problems:?}"
        );
        assert_eq!(params["contract"], "acc://alice.acme/ledger");
        assert_eq!(params["function"], "settle_up");

        // Record what was emitted for infrix-core's fence, which feeds this file
        // to the node's own admission validator. Refresh after an intentional
        // change with INFRIX_UPDATE_GOAL_EMISSIONS=1.
        let mut emissions = vec![json!({
            "sdk": "rust",
            "helper": "#[governed]",
            "goal": {"type": goal, "customParams": params},
        })];
        emissions.extend(ledger_act_emissions());
        let rendered = json!({ "emissions": emissions });
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/goal-emissions.json");
        if std::env::var("INFRIX_UPDATE_GOAL_EMISSIONS").as_deref() == Ok("1") {
            let mut text = serde_json::to_string_pretty(&rendered).expect("serialisable");
            text.push('\n');
            std::fs::write(path, text).expect("write goal-emissions.json");
        }
        let on_disk: Value = serde_json::from_str(
            &std::fs::read_to_string(path).unwrap_or_else(|e| panic!("cannot read {path}: {e}")),
        )
        .expect("goal-emissions.json is valid JSON");
        assert_eq!(
            on_disk, rendered,
            "tests/goal-emissions.json is stale: re-run with INFRIX_UPDATE_GOAL_EMISSIONS=1 and let infrix-core re-check it"
        );
    }
}
