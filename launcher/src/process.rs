use std::process::{
    Child,
    ExitStatus,
};

use parking_lot::Mutex;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProcessState {
    None,
    Running,
    Exited(ExitStatus),
}

pub struct ProcessTracker {
    child: Mutex<Option<Child>>,
}

impl ProcessTracker {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            child: Mutex::new(None),
        }
    }

    pub fn set(&self, child: Child) {
        *self.child.lock() = Some(child);
    }

    /// Checks whether the stored child process is still running, returning its
    /// exit status once if it has terminated.
    #[must_use]
    pub fn poll(&self) -> ProcessState {
        let mut guard = self.child.lock();
        let Some(child) = guard.as_mut() else {
            return ProcessState::None;
        };

        match child.try_wait() {
            Ok(None) => ProcessState::Running,
            Ok(Some(status)) => {
                *guard = None;
                ProcessState::Exited(status)
            }
            Err(_) => {
                *guard = None;
                ProcessState::None
            }
        }
    }

    /// Cleans up the stored child process if it has exited.
    #[must_use]
    pub fn is_running(&self) -> bool {
        matches!(self.poll(), ProcessState::Running)
    }

    pub fn kill(&self) -> anyhow::Result<()> {
        let child = self.child.lock().take();

        if let Some(mut child) = child {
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
