//! The files in which the command line of `cli.py` receives JSON and keeps agent sessions.

use crate::measure::{is_link, resolve_loosely};
use crate::plane::Plane;
use crate::record::{field, record, shown};
use crate::{Record, Result};
use adk_assurance::error::require;
use adk_assurance::json::{encode, object, py_str};
use serde_json::Value;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::Path;

/// An error that says which file it is about.
pub(crate) fn named(path: &Path) -> impl Fn(std::io::Error) -> std::io::Error + '_ {
    move |error| std::io::Error::new(error.kind(), format!("{}: {error}", path.display()))
}

/// The JSON of a file, with an error that says which file it is about.
pub(crate) fn json_of(path: &Path) -> Result<Value> {
    let bytes = std::fs::read(path).map_err(named(path))?;
    let parsed = serde_json::from_slice(&bytes).map_err(std::io::Error::from);
    Ok(parsed.map_err(named(path))?)
}

/// `read_input`: an object of at most 1 MiB, or an empty one without a file.
pub fn read_input(path: Option<&Path>) -> Result<Record> {
    let Some(path) = path else {
        return Ok(Record::new());
    };
    require(
        std::fs::metadata(path).map_err(named(path))?.len() <= 1_048_576,
        "INPUT_TOO_LARGE",
        "JSON input exceeds 1 MiB",
    )?;
    let data = json_of(path)?;
    let data = match data {
        Value::Object(data) => Some(data),
        _ => None,
    };
    require(
        data.is_some(),
        "INVALID_INPUT",
        "JSON input must be an object",
    )?;
    Ok(data.unwrap_or_default())
}

fn private(options: &mut OpenOptions) -> &mut OpenOptions {
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(options, 0o600);
    options.write(true)
}

#[cfg(unix)]
fn owner_only(file: &File) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    file.set_permissions(std::fs::Permissions::from_mode(0o600))
}

#[cfg(not(unix))]
fn owner_only(_file: &File) -> std::io::Result<()> {
    Ok(())
}

/// `write_session`: the session of a claim, readable only by its owner. The permissions are
/// set before the token is written, where Python sets them afterwards.
pub fn write_session(path: &Path, token: &str) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut file = private(&mut OpenOptions::new())
        .create(true)
        .truncate(true)
        .open(path)?;
    owner_only(&file)?;
    // `json.dumps` puts a space after the colon.
    let text = adk_assurance::dumps::dumps_sorted(&object([("session", token.into())]));
    file.write_all(format!("{text}\n").as_bytes())?;
    Ok(())
}

/// `session`: the token in a session file.
pub fn read_session(path: Option<&Path>) -> Result<String> {
    let usable = path.filter(|path| path.is_file() && !is_link(path));
    require(
        usable.is_some(),
        "SESSION_REQUIRED",
        "Supply --session-file created by agent join",
    )?;
    Ok(py_str(field(&read_input(usable)?, "session")?))
}

/// `agent join --session-file`: the token goes to a new file outside the project and is not
/// part of the answer.
pub fn join(
    plane: &mut Plane,
    name: &str,
    capabilities: &[String],
    session_file: Option<&Path>,
) -> Result<Record> {
    let free = session_file.filter(|path| !path.exists());
    require(
        free.is_some(),
        "SESSION_DESTINATION",
        "Choose a new --session-file outside the repository",
    )?;
    let path = free.unwrap_or(Path::new(""));
    require(
        !resolve_loosely(path)?.starts_with(&plane.env.root),
        "SECRET_PATH",
        "Keep agent sessions outside the repository",
    )?;
    // The file comes first: an agent whose token could not be kept would be of no use.
    let mut file = private(&mut OpenOptions::new())
        .create_new(true)
        .open(path)?;
    let joined = plane.join(name, capabilities).and_then(|joined| {
        file.write_all(encode(&Value::Object(joined.clone())).as_bytes())?;
        Ok(joined)
    });
    if joined.is_err() {
        drop(file);
        std::fs::remove_file(path)?;
    }
    let joined = joined?;
    Ok(record([
        ("id", joined["id"].clone()),
        ("name", joined["name"].clone()),
        ("session_file", shown(path).into()),
    ]))
}
