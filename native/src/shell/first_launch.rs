use std::{fs, path::Path};

pub(super) fn claim(base: &Path) -> bool {
    // Older releases may have a library without an explicit profile registry.
    for path in [base.join("Library.json"), base.join("profiles/registry.json")] {
        if !matches!(path.try_exists(), Ok(false)) {
            return false;
        }
    }
    fs::create_dir_all(base).is_ok()
        && fs::File::create_new(base.join("welcome-shown")).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn welcome_only_for_a_new_installation() {
        let base = std::env::temp_dir().join(format!("mochy-welcome-{}-{:?}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        let fresh = base.join("fresh");
        assert!(claim(&fresh));
        assert!(!claim(&fresh));
        let legacy = base.join("legacy");
        fs::create_dir_all(&legacy).unwrap();
        fs::write(legacy.join("Library.json"), "{}").unwrap();
        assert!(!claim(&legacy));
        let registered = base.join("registered");
        fs::create_dir_all(registered.join("profiles")).unwrap();
        fs::write(registered.join("profiles/registry.json"), "{}").unwrap();
        assert!(!claim(&registered));
        fs::remove_dir_all(base).unwrap();
    }
}
