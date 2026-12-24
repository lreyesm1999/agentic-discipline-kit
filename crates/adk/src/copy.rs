//! A temporary copy of the control database, to find out what a change does without doing it.

use std::fs;

use adk_assurance_plane::{Plane, StoreError};
use tempfile::TempDir;

/// The copy is deleted with this, after the plane that has it open.
pub struct Copy {
    pub plane: Plane,
    _directory: TempDir,
}

impl Copy {
    /// Its plane has a folder of its own, with nothing but the database.
    pub fn of(plane: &Plane) -> Result<Copy, StoreError> {
        let directory = tempfile::Builder::new().prefix("adk-copy-").tempdir()?;
        let control = directory.path().join(".agentic").join("control");
        fs::create_dir_all(&control)?;
        let path = control.join("state.db");
        let connection = plane.store.connection();
        connection.execute("VACUUM INTO ?1", [path.to_string_lossy()])?;
        Ok(Copy {
            plane: Plane::open(directory.path())?,
            _directory: directory,
        })
    }
}
