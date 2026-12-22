//! Export a sheet and its preview together, even when a destination cannot be replaced.

use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

fn at(path: &Path, error: io::Error) -> io::Error {
    io::Error::new(error.kind(), format!("{}: {error}", path.display()))
}

/// Prepare both outputs on the destination volume. Do not replace links, directories or protected files.
fn prepare(path: &Path, staged: &Path, bytes: &[u8]) -> io::Result<bool> {
    let previous = match path.symlink_metadata() {
        Ok(meta) if meta.is_file() => {
            fs::OpenOptions::new().write(true).open(path)?;
            Some(meta.permissions())
        }
        Ok(_) => return Err(io::Error::other("expected a regular file")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(e),
    };
    let mut file = fs::File::create_new(staged)?;
    let exists = previous.is_some();
    if let Some(permissions) = previous {
        file.set_permissions(permissions)?;
    }
    file.write_all(bytes)?;
    file.sync_all()?;
    Ok(exists)
}

/// The program goes last. Until that rename succeeds, the old preview can be restored.
fn install(folder: &Path, code: &Path, picture: &Path, had_picture: bool) -> io::Result<()> {
    let old = folder.join("previous.png");
    if had_picture {
        fs::rename(picture, &old).map_err(|e| at(picture, e))?;
    }
    let mut replaced = false;
    let result = fs::rename(folder.join("new.png"), picture).map_err(|e| at(picture, e)).and_then(|()| {
        replaced = true;
        fs::rename(folder.join("new.gcode"), code).map_err(|e| at(code, e))
    });
    if let Err(error) = result {
        let undo = if had_picture {
            fs::rename(&old, picture)
        } else if replaced {
            fs::remove_file(picture)
        } else {
            Ok(())
        };
        if let Err(e) = undo {
            return Err(io::Error::other(format!(
                "{error}; could not restore {}: {e}; check {}",
                picture.display(),
                folder.display()
            )));
        }
        return Err(error);
    }
    if had_picture {
        fs::remove_file(&old).map_err(|e| at(&old, e))?;
    }
    Ok(())
}

/// A folder beside the destination that nobody else looks into.
fn workplace(folder: &Path) -> io::Result<()> {
    let builder = &mut fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt as _;
        builder.mode(0o700);
    }
    builder.create(folder).map_err(|e| at(folder, e))
}

pub(super) fn save(code: &Path, program: &[u8], picture: &Path, png: &[u8]) -> io::Result<()> {
    // The same sheet cannot be installed by two exporters at once. Leave a failed recovery for its owner.
    let folder = code.with_extension("gcode.tmp");
    workplace(&folder)?;
    let result = (|| {
        prepare(code, &folder.join("new.gcode"), program).map_err(|e| at(code, e))?;
        let previous = prepare(picture, &folder.join("new.png"), png).map_err(|e| at(picture, e))?;
        install(&folder, code, picture, previous)
    })();
    // Never delete a backup that could not be restored.
    let _ = fs::remove_file(folder.join("new.png"));
    let _ = fs::remove_file(folder.join("new.gcode"));
    let _ = fs::remove_dir(folder);
    result
}

/// A PDF made ready beside its destination, which stays as it is until [`Staged::install`]. So a place that cannot be
/// written to is found out before any other file is replaced.
pub(super) struct Staged {
    folder: PathBuf,
    path: PathBuf,
}

impl Staged {
    pub(super) fn new(path: PathBuf, bytes: &[u8]) -> io::Result<Self> {
        let folder = path.with_extension("pdf.tmp");
        workplace(&folder)?;
        let staged = Self { folder, path };
        prepare(&staged.path, &staged.file(), bytes).map_err(|e| at(&staged.path, e))?;
        Ok(staged)
    }

    fn file(&self) -> PathBuf {
        self.folder.join("new.pdf")
    }

    /// Puts it in its place and tells which that is.
    pub(super) fn install(self) -> io::Result<PathBuf> {
        fs::rename(self.file(), &self.path).map_err(|e| at(&self.path, e))?;
        Ok(self.path.clone())
    }
}

impl Drop for Staged {
    fn drop(&mut self) {
        let _ = fs::remove_file(self.file());
        let _ = fs::remove_dir(&self.folder);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failure_on_the_last_rename_restores_the_previous_pair() {
        let folder = std::env::temp_dir().join(format!("vecscribe-rollback-{}", std::process::id()));
        fs::create_dir(&folder).unwrap();
        let code = folder.join("a.gcode");
        let picture = folder.join("a.png");
        fs::write(&code, b"old program").unwrap();
        // Withhold new.gcode so the second rename fails after the new preview has been placed.
        for previous in [false, true] {
            if previous {
                fs::write(&picture, b"old picture").unwrap();
            }
            fs::write(folder.join("new.png"), b"new picture").unwrap();
            assert!(install(&folder, &code, &picture, previous).is_err());
            assert_eq!(fs::read(&code).unwrap(), b"old program");
            assert_eq!(picture.exists(), previous);
            if previous {
                assert_eq!(fs::read(&picture).unwrap(), b"old picture");
            }
            assert!(!folder.join("previous.png").exists());
        }
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_pdf_that_is_not_installed_leaves_the_old_one_and_no_folder() {
        let folder = std::env::temp_dir().join(format!("vecscribe-staged-{}", std::process::id()));
        fs::create_dir(&folder).unwrap();
        let path = folder.join("a.pdf");
        fs::write(&path, b"old").unwrap();
        let staged = Staged::new(path.clone(), b"new").unwrap();
        assert!(Staged::new(path.clone(), b"another").is_err(), "one at a time");
        assert!(staged.file().is_file(), "the first is left alone");
        drop(staged);
        assert_eq!((fs::read(&path).unwrap(), fs::read_dir(&folder).unwrap().count()), (b"old".to_vec(), 1));
        assert_eq!(Staged::new(path.clone(), b"new").unwrap().install().unwrap(), path);
        assert_eq!((fs::read(&path).unwrap(), fs::read_dir(&folder).unwrap().count()), (b"new".to_vec(), 1));
        fs::remove_dir_all(folder).unwrap();
    }
}
