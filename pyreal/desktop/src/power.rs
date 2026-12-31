//! The client's own reading for the Client Monitor and the hold on sleep for automation, over
//! `pyreal-power`, installed in the client runtime at start.

use pyreal_client_runtime::monitor::Reading;
use pyreal_client_runtime::platform::keep_awake::KeepAwake;

pub use pyreal_power::{memory_kinds, turn, MemoryKinds};

/// Install the process reading and the hold.
pub fn install() {
    pyreal_client_runtime::monitor::install_reader(read);
    pyreal_client_runtime::platform::keep_awake::install(|| Box::new(SystemHold::default()));
}

fn read() -> Option<Reading> {
    pyreal_power::usage().map(|u| Reading {
        cpu_secs: u.cpu_secs,
        memory_bytes: u.memory_bytes,
        energy_joules: u.energy_joules,
    })
}

/// The system's hold on sleep, with a log line for each change.
#[derive(Debug, Default)]
struct SystemHold(pyreal_power::SleepHold);

impl KeepAwake for SystemHold {
    fn hold(&mut self) {
        self.0.hold();
        tracing::info!(
            "kept the computer awake for automation: {:?}",
            self.0.holding()
        );
    }
    fn release(&mut self) {
        self.0.release();
        tracing::info!("let the computer sleep again");
    }
    fn refresh(&mut self) {
        let before = self.0.holding();
        self.0.refresh();
        if self.0.holding() != before {
            tracing::info!(
                "the hold on sleep followed the power source: {:?}",
                self.0.holding()
            );
        }
    }
}
