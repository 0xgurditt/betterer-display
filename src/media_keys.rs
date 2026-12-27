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
    pub fn needs_access(self) -> bool {
        self == Self::NeedsAccess
    }

    pub fn refresh(&mut self, enabled: bool, trusted: bool, start: impl FnOnce() -> bool, stop: impl FnOnce()) -> bool {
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

/// A fresh read overrides the cached AX answer until that answer changes.
pub struct PermissionPoll {
    last_local: bool,
    retries: u8,
}

impl PermissionPoll {
    pub fn new(local: bool) -> Self {
        Self { last_local: local, retries: 0 }
    }

    pub fn needs_fresh_read(&mut self, privacy_changed: bool) -> bool {
        if privacy_changed {
            self.retries = 3;
        }
        self.retries > 0
    }

    pub fn resolve(&mut self, local: bool, fresh: Option<bool>) -> Option<bool> {
        let permission = if self.retries > 0 {
            self.retries = if fresh.is_some() { 0 } else { self.retries - 1 };
            fresh
        } else {
            (local != self.last_local).then_some(local)
        };
        // A failed probe must not consume a change needed by the fallback.
        if permission.is_some() {
            self.last_local = local;
        }
        permission
    }
}

pub const CHECK_ARGUMENT: &str = "--check-accessibility";
pub const GRANTED: i32 = 20;
pub const DENIED: i32 = 21;

/// Run the same signed executable without initializing GPUI or the media tap.
/// A failed or interrupted check is not evidence of revocation.
pub fn fresh_access() -> Option<bool> {
    use std::time::{Duration, Instant};

    let mut child = std::process::Command::new(std::env::current_exe().ok()?).arg(CHECK_ARGUMENT).spawn().ok()?;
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
    use super::{MediaKeys::*, PermissionPoll};

    #[test]
    fn failed_reads_preserve_local_grants_and_revocations() {
        for initial in [false, true] {
            let mut poll = PermissionPoll::new(initial);
            for attempt in 0..3 {
                assert!(poll.needs_fresh_read(attempt == 0));
                assert_eq!(poll.resolve(!initial, None), None);
            }
            assert!(!poll.needs_fresh_read(false));
            assert_eq!(poll.resolve(!initial, None), Some(!initial));
            assert_eq!(poll.resolve(!initial, None), None);
        }
    }

    #[test]
    fn fresh_read_wins_over_stale_local_answer() {
        let mut poll = PermissionPoll::new(false);
        assert!(poll.needs_fresh_read(true));
        assert_eq!(poll.resolve(false, Some(true)), Some(true));
        assert!(!poll.needs_fresh_read(false));
        assert_eq!(poll.resolve(false, None), None);
    }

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

    #[test]
    fn updated_build_uses_its_own_grant_even_when_cached_status_disagrees() {
        for granted in [true, false] {
            let mut poll = PermissionPoll::new(!granted);
            let mut keys = Disabled;
            keys.refresh(true, !granted, || true, || {});
            assert!(poll.needs_fresh_read(true));
            let permission = poll.resolve(!granted, Some(granted)).unwrap();
            assert!(keys.refresh(true, permission, || true, || {}));
            assert_eq!(keys.needs_access(), !granted);
            // Another stale local reading must not undo the fresh result.
            assert!(!poll.needs_fresh_read(false));
            assert_eq!(poll.resolve(!granted, None), None);
        }
    }

    #[test]
    fn only_missing_permission_prompts_even_if_listener_cannot_start() {
        let mut keys = Disabled;
        assert!(!keys.needs_access());
        keys.refresh(true, false, || panic!(), || panic!());
        assert!(keys.needs_access());
        keys.refresh(true, true, || false, || panic!());
        assert!(!keys.needs_access());
        keys.refresh(true, true, || true, || panic!());
        assert!(!keys.needs_access());
    }

    #[test]
    fn failed_probes_do_not_revoke_a_confirmed_grant_or_retry_forever() {
        let mut poll = PermissionPoll::new(true);
        for attempt in 0..3 {
            assert!(poll.needs_fresh_read(attempt == 0));
            assert_eq!(poll.resolve(true, None), None);
        }
        assert!(!poll.needs_fresh_read(false));
        assert_eq!(poll.resolve(true, None), None);
        assert!(poll.needs_fresh_read(true));
        assert_eq!(poll.resolve(true, Some(false)), Some(false));
    }
}
