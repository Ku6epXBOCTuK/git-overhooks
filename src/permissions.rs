use std::{fs, os::unix::fs::PermissionsExt, path::Path};

use crate::error::AppError;

pub(crate) fn make_executable(path: &Path) -> Result<(), AppError> {
    let mut permissions = fs::metadata(path)
        .map_err(|source| AppError::Access {
            path: path.to_path_buf(),
            source,
        })?
        .permissions();
    let mode = permissions.mode() & 0o7777;

    if mode & 0o111 == 0o111 {
        return Ok(());
    }

    permissions.set_mode(mode | 0o111);
    fs::set_permissions(path, permissions).map_err(|source| AppError::Access {
        path: path.to_path_buf(),
        source,
    })
}

pub(crate) fn add_exec_bits(root: &Path) -> Result<usize, AppError> {
    let mut dirs = vec![root.to_path_buf()];
    let mut changed = 0;

    while let Some(dir) = dirs.pop() {
        let entries = fs::read_dir(&dir).map_err(|source| AppError::Access {
            path: dir.clone(),
            source,
        })?;

        for entry in entries {
            let entry = entry.map_err(|source| AppError::Access {
                path: dir.clone(),
                source,
            })?;
            let path = entry.path();
            // NOTE: file_type() does not follow links, so a link cannot change
            // a file outside the tree.
            let kind = entry.file_type().map_err(|source| AppError::Access {
                path: path.clone(),
                source,
            })?;

            if kind.is_dir() {
                dirs.push(path);
            } else if kind.is_file() && set_exec_bit(&path)? {
                changed += 1;
            }
        }
    }

    Ok(changed)
}

pub(crate) fn is_executable(path: &Path) -> bool {
    fs::metadata(path).is_ok_and(|meta| meta.permissions().mode() & 0o111 != 0)
}

fn set_exec_bit(path: &Path) -> Result<bool, AppError> {
    let mut permissions = fs::metadata(path)
        .map_err(|source| AppError::Access {
            path: path.to_path_buf(),
            source,
        })?
        .permissions();
    let mode = permissions.mode() & 0o7777;

    if mode & 0o111 == 0o111 {
        return Ok(false);
    }

    permissions.set_mode(mode | 0o111);
    fs::set_permissions(path, permissions).map_err(|source| AppError::Access {
        path: path.to_path_buf(),
        source,
    })?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("goh-perms-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn mode(path: &Path) -> u32 {
        fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[test]
    fn nested_files_get_executable_bits() {
        let root = temp("nested");
        fs::create_dir_all(root.join("hooks.d/pre-commit.d")).unwrap();
        let script = root.join("hooks.d/pre-commit.d/01.sh");
        fs::write(&script, "exit 0\n").unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o644)).unwrap();

        let changed = add_exec_bits(&root).unwrap();

        assert_eq!(changed, 1);
        assert_eq!(mode(&script), 0o755);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn existing_write_bits_are_kept() {
        let root = temp("mode");
        let script = root.join("01.sh");
        fs::write(&script, "exit 0\n").unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o640)).unwrap();

        assert_eq!(add_exec_bits(&root).unwrap(), 1);
        assert_eq!(mode(&script), 0o751);
        assert_eq!(add_exec_bits(&root).unwrap(), 0);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn symlink_target_outside_is_not_changed() {
        let root = temp("link");
        let outside = temp("link-outside");
        let target = outside.join("target.sh");
        fs::write(&target, "exit 0\n").unwrap();
        let link = root.join("linked.sh");
        let made = std::os::unix::fs::symlink(&target, &link).is_ok();

        if made {
            assert_eq!(add_exec_bits(&root).unwrap(), 0);
            assert_eq!(mode(&target) & 0o111, 0);
        }

        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(&outside);
    }
}
