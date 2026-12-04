use std::env;
use std::fs::{self, File};
use std::io;
use std::path::PathBuf;

use crate::Result;

pub fn manage(directory: Option<PathBuf>, uninstall: bool) -> Result<()> {
    let directory = match directory {
        Some(path) => std::path::absolute(path)?,
        None => default_bin_dir()?,
    };
    let source = env::current_exe()?;
    let destination = directory.join(format!("adk{}", env::consts::EXE_SUFFIX));
    match destination.symlink_metadata() {
        Ok(metadata) => {
            if !metadata.is_file()
                || metadata.len() != source.metadata()?.len()
                || fs::read(&source)? != fs::read(&destination)?
            {
                return Err("the destination belongs to another installation; choose a different directory or use its original package".into());
            }
            if uninstall {
                fs::remove_file(&destination)?;
                println!("Removed {}", destination.display());
            } else {
                println!("Already installed at {}", destination.display());
            }
            return Ok(());
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound && uninstall => {
            println!("No installation at {}", destination.display());
            return Ok(());
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }

    fs::create_dir_all(&directory)?;
    let mut staged = tempfile::NamedTempFile::new_in(directory)?;
    io::copy(&mut File::open(source)?, staged.as_file_mut())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        staged
            .as_file()
            .set_permissions(fs::Permissions::from_mode(0o755))?;
    }
    staged.as_file().sync_all()?;
    staged
        .persist_noclobber(&destination)
        .map_err(|error| error.error)?;
    println!("Installed {}", destination.display());
    Ok(())
}

fn default_bin_dir() -> Result<PathBuf> {
    #[cfg(windows)]
    let (variable, relative) = ("LOCALAPPDATA", "Programs/AgenticDiscipline/bin");
    #[cfg(unix)]
    let (variable, relative) = ("HOME", ".local/bin");
    let base = env::var_os(variable)
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .ok_or("the per-user bin directory is unavailable; supply --bin-dir")?;
    Ok(base.join(relative))
}
