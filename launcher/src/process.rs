use std::process::{
    Child,
    ExitStatus,
};

use parking_lot::Mutex;

/// A spawned child, or the status it terminated with.
///
/// The status is latched rather than read once: several systems ask whether the
/// app is running, and a tracker that answered `None` after the first of them
/// saw the exit would report a crash as "nothing ever launched".
enum Slot {
    Empty,
    Running(Child),
    Exited(ExitStatus),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProcessState {
    None,
    Running,
    Exited(ExitStatus),
}

pub struct ProcessTracker {
    slot: Mutex<Slot>,
}

impl ProcessTracker {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            slot: Mutex::new(Slot::Empty),
        }
    }

    /// Replaces the stored child, killing the one it displaces so a second
    /// launch cannot leave the first unreaped.
    pub fn replace(&self, child: Child) {
        let previous = std::mem::replace(&mut *self.slot.lock(), Slot::Running(child));
        if let Slot::Running(mut previous) = previous {
            let _ = previous.kill();
            let _ = previous.wait();
        }
    }

    /// The child's state, asking the operating system for it while it is
    /// running and answering from the latched status once it has terminated.
    #[must_use]
    pub fn poll(&self) -> ProcessState {
        let mut guard = self.slot.lock();

        let (state, next) = match std::mem::replace(&mut *guard, Slot::Empty) {
            Slot::Empty => (ProcessState::None, Slot::Empty),
            Slot::Exited(status) => (ProcessState::Exited(status), Slot::Exited(status)),
            Slot::Running(mut child) => match child.try_wait() {
                // On `Err` the process was lost without a status. Keep the
                // handle and ask again rather than invent an outcome.
                Ok(None) | Err(_) => (ProcessState::Running, Slot::Running(child)),
                Ok(Some(status)) => (ProcessState::Exited(status), Slot::Exited(status)),
            },
        };

        *guard = next;
        state
    }

    /// Whether the child is still running.
    #[must_use]
    pub fn is_running(&self) -> bool {
        matches!(self.poll(), ProcessState::Running)
    }

    pub fn kill(&self) -> anyhow::Result<()> {
        let slot = std::mem::replace(&mut *self.slot.lock(), Slot::Empty);

        if let Slot::Running(mut child) = slot {
            child.kill()?;
            // Reaps the process; dropping a `Child` does not.
            child.wait()?;
        }

        Ok(())
    }
}

impl Default for ProcessTracker {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use std::{
        process::Command,
        thread::sleep,
        time::Duration,
    };

    use super::*;

    /// Polls until the child has terminated, so the test does not race the
    /// process it spawned.
    fn poll_until_exited(tracker: &ProcessTracker) -> ExitStatus {
        for _ in 0..200 {
            if let ProcessState::Exited(status) = tracker.poll() {
                return status;
            }
            sleep(Duration::from_millis(10));
        }
        panic!("the child never terminated");
    }

    #[test]
    fn a_failed_child_reports_its_status_to_every_poller() {
        let tracker = ProcessTracker::default();
        tracker.replace(
            Command::new("sh")
                .arg("-c")
                .arg("exit 3")
                .spawn()
                .expect("spawn"),
        );

        let first = poll_until_exited(&tracker);
        assert_eq!(first.code(), Some(3));

        assert_eq!(
            tracker.poll(),
            ProcessState::Exited(first),
            "the second poller must see the same status, not `None`"
        );
        assert!(!tracker.is_running());
        assert_eq!(
            tracker.poll(),
            ProcessState::Exited(first),
            "the status must stay readable for as long as the tracker lives"
        );
    }

    #[test]
    fn a_tracker_that_never_launched_reports_none() {
        let tracker = ProcessTracker::default();

        assert_eq!(tracker.poll(), ProcessState::None);
        assert!(!tracker.is_running());
    }

    #[test]
    fn killing_a_terminated_child_clears_it() {
        let tracker = ProcessTracker::default();
        tracker.replace(
            Command::new("sh")
                .arg("-c")
                .arg("exit 0")
                .spawn()
                .expect("spawn"),
        );
        poll_until_exited(&tracker);

        tracker.kill().expect("kill");

        assert_eq!(tracker.poll(), ProcessState::None);
    }

    #[test]
    fn replacing_a_running_child_reaps_the_old_one() {
        let tracker = ProcessTracker::default();
        tracker.replace(
            Command::new("sh")
                .arg("-c")
                .arg("sleep 30")
                .spawn()
                .expect("spawn"),
        );
        assert!(tracker.is_running());

        tracker.replace(
            Command::new("sh")
                .arg("-c")
                .arg("exit 0")
                .spawn()
                .expect("spawn"),
        );

        let status = poll_until_exited(&tracker);
        assert!(
            status.success(),
            "the replacement is what the tracker holds"
        );
    }
}
