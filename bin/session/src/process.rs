// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! Children of the session, each in a process group of its own so that
//! signals also reach the processes they start.

use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use rustix::process::{Pid, Signal, kill_process_group, test_kill_process_group};
use tokio::process::Child;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Kind {
    Autostart,
    Launched,
}

#[derive(Clone, Copy, Debug)]
struct Group {
    pid: Pid,
    kind: Kind,
}

/// Process groups that the session stops on logout
#[derive(Clone, Default)]
pub(crate) struct Groups(Arc<Mutex<Vec<Group>>>);

impl Groups {
    /// Reaps the child in the background and stops its group on logout
    pub(crate) fn track(&self, name: String, mut child: Child, kind: Kind) {
        let Some(pid) = child.id().and_then(|id| Pid::from_raw(id as i32)) else {
            return;
        };
        self.lock().push(Group { pid, kind });
        let groups = self.clone();
        tokio::spawn(async move {
            match child.wait().await {
                Ok(status) if !status.success() => eprintln!("{name} exited: {status}"),
                Ok(_) => {}
                Err(error) => eprintln!("Could not wait for {name}: {error}"),
            }
            // Its children may live on in the group; once they are gone too,
            // forget the group before its ID can be reused
            if test_kill_process_group(pid).is_err() {
                groups.lock().retain(|group| group.pid != pid);
            }
        });
    }

    /// Reaps the child in the background without stopping it on logout
    pub(crate) fn reap(name: String, mut child: Child) {
        tokio::spawn(async move {
            if let Err(error) = child.wait().await {
                eprintln!("Could not wait for {name}: {error}");
            }
        });
    }

    /// Stops the groups of one kind, the most recent first
    pub(crate) async fn terminate(&self, kind: Kind, timeout: Duration) {
        let pids: Vec<Pid> = {
            let mut groups = self.lock();
            let (stopping, kept) = groups.drain(..).partition(|group| group.kind == kind);
            *groups = kept;
            stopping.into_iter().rev().map(|group| group.pid).collect()
        };
        terminate_groups(&pids, timeout).await;
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<Group>> {
        self.0.lock().unwrap_or_else(|error| error.into_inner())
    }
}

/// SIGTERM to each group, and SIGKILL to those still there after `timeout`
pub(crate) async fn terminate_groups(pids: &[Pid], timeout: Duration) {
    let mut alive: Vec<Pid> = pids
        .iter()
        .copied()
        .filter(|pid| kill_process_group(*pid, Signal::TERM).is_ok())
        .collect();
    let deadline = tokio::time::Instant::now() + timeout;
    while !alive.is_empty() && tokio::time::Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(50)).await;
        alive.retain(|pid| test_kill_process_group(*pid).is_ok());
    }
    for pid in alive {
        eprintln!(
            "Process group {} did not stop, killing it",
            pid.as_raw_nonzero()
        );
        let _ = kill_process_group(pid, Signal::KILL);
    }
}

pub(crate) fn pid_of(child: &Child) -> Option<Pid> {
    child.id().and_then(|id| Pid::from_raw(id as i32))
}

#[cfg(test)]
mod tests {
    use std::process::Stdio;

    use super::*;

    fn spawn(script: &str) -> Child {
        tokio::process::Command::new("sh")
            .args(["-c", script])
            .process_group(0)
            .stdin(Stdio::null())
            .spawn()
            .unwrap()
    }

    #[tokio::test]
    async fn stops_the_whole_group() {
        let mut child = spawn("sleep 30 & sleep 30 & wait");
        let pid = pid_of(&child).unwrap();
        tokio::time::sleep(Duration::from_millis(100)).await;

        // A leader that is not reaped keeps its group, as callers know
        let start = tokio::time::Instant::now();
        let pids = [pid];
        let (_, status) = tokio::join!(
            terminate_groups(&pids, Duration::from_secs(5)),
            child.wait()
        );

        assert!(status.is_ok());
        assert!(test_kill_process_group(pid).is_err());
        assert!(start.elapsed() < Duration::from_secs(2));
    }

    #[tokio::test]
    async fn kills_groups_that_ignore_sigterm() {
        let mut child = spawn("trap '' TERM; sleep 30 & wait");
        let pid = pid_of(&child).unwrap();
        tokio::time::sleep(Duration::from_millis(100)).await;

        terminate_groups(&[pid], Duration::from_millis(200)).await;

        assert!(child.wait().await.unwrap().code().is_none());
    }

    #[tokio::test]
    async fn terminates_one_kind_at_a_time() {
        let groups = Groups::default();
        let launched = spawn("sleep 30");
        let autostart = spawn("sleep 30");
        let autostart_pid = pid_of(&autostart).unwrap();
        groups.track("launched".into(), launched, Kind::Launched);
        groups.track("autostart".into(), autostart, Kind::Autostart);

        groups
            .terminate(Kind::Launched, Duration::from_secs(5))
            .await;
        assert!(test_kill_process_group(autostart_pid).is_ok());

        groups
            .terminate(Kind::Autostart, Duration::from_secs(5))
            .await;
        assert!(groups.lock().is_empty());
    }
}
