//! Permission and event-tap lifecycle shared by the panel and Settings.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MediaKeys {
    #[default]
    Disabled,
    NeedsAccess,
    Active,
    Unavailable,
}

impl MediaKeys {
    pub fn refresh(
        &mut self,
        enabled: bool,
        trusted: bool,
        start: impl FnOnce() -> bool,
        stop: impl FnOnce(),
    ) -> bool {
        let previous = *self;
        if previous == Self::Active && !(enabled && trusted) {
            stop();
        }
        *self = if !enabled {
            Self::Disabled
        } else if !trusted {
            Self::NeedsAccess
        } else if previous == Self::Active || start() {
            Self::Active
        } else {
            Self::Unavailable
        };
        previous != *self
    }
}

pub const CHECK_ARGUMENT: &str = "--check-accessibility";
pub const GRANTED: i32 = 20;
pub const DENIED: i32 = 21;

/// Run the same signed executable without initializing GPUI or the media tap.
/// A failed or interrupted check is not evidence of revocation.
pub fn fresh_access() -> Option<bool> {
    use std::time::{Duration, Instant};

    let mut child = std::process::Command::new(std::env::current_exe().ok()?)
        .arg(CHECK_ARGUMENT)
        .spawn()
        .ok()?;
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                return match status.code()? {
                    GRANTED => Some(true),
                    DENIED => Some(false),
                    _ => None,
                };
            }
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::MediaKeys::*;

    #[test]
    fn grant_revoke_and_restore() {
        let mut keys = Disabled;
        assert!(keys.refresh(true, false, || panic!(), || panic!()));
        assert_eq!(keys, NeedsAccess);
        assert!(keys.refresh(true, true, || true, || panic!()));
        assert_eq!(keys, Active);
        assert!(!keys.refresh(true, true, || panic!(), || panic!()));
        let mut stopped = false;
        assert!(keys.refresh(true, false, || panic!(), || stopped = true));
        assert!(stopped);
        assert_eq!(keys, NeedsAccess);
        assert!(keys.refresh(true, true, || true, || panic!()));
        assert_eq!(keys, Active);
    }

    #[test]
    fn disabled_controls_and_tap_failures_do_not_request_access() {
        let mut keys = Disabled;
        assert!(!keys.refresh(false, false, || panic!(), || panic!()));
        assert!(keys.refresh(true, true, || false, || panic!()));
        assert_eq!(keys, Unavailable);
        assert!(keys.refresh(true, true, || true, || panic!()));
        assert_eq!(keys, Active);
        assert!(keys.refresh(false, true, || panic!(), || {}));
        assert_eq!(keys, Disabled);
    }
}
