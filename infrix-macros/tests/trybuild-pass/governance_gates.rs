use infrix_sdk::{require_approval, require_capability, require_role};
use infrix_types::Error;

#[require_role("admin")]
fn admin_only() -> Result<(), Error> {
    Ok(())
}

#[require_capability("token:transfer")]
fn transfer() -> Result<(), Error> {
    Ok(())
}

#[require_approval(threshold = 2)]
fn withdraw() -> Result<(), Error> {
    Ok(())
}

#[require_approval(threshold = 3, role = "board_member")]
fn dissolve() -> Result<(), Error> {
    Ok(())
}

fn main() {
    // no node answers here, so every gate stays closed
    assert_eq!(admin_only(), Err(Error::RoleRequired));
    assert_eq!(transfer(), Err(Error::CapabilityDenied));
    assert!(withdraw().is_err());
    assert!(dissolve().is_err());
}
