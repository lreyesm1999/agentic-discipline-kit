//! `diagnostics.py`: the health of the installation, of the audit chain and of the proof.

use crate::assurance::service;
use crate::record::record;
use crate::{Plane, Record, Result, host};

/// `doctor`. Python runs its own command line for the installation; the host answers here.
pub fn doctor(plane: &Plane) -> Result<Record> {
    let (installed, installation) = host::of(plane)?.installation(&plane.env.root)?;
    let audit = plane.store.audit()?.to_json();
    let assurance = service::integrity(&plane.env, &plane.store)?;
    let healthy = installed && audit["status"] == "PASS" && assurance["status"] != "FAIL";
    Ok(record([
        ("status", if healthy { "PASS" } else { "FAIL" }.into()),
        ("installation", installation),
        ("control_audit", audit),
        ("assurance_integrity", assurance.into()),
    ]))
}
