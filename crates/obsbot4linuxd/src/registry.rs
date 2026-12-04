// SPDX-License-Identifier: GPL-3.0-or-later

//! The registry thread (5.3): one scan a second through `trait Bus`, plug and unplug.
//! Written in task b-09-registry.

use crate::Timing;
use crate::daemon::Fatal;
use crate::hotplug::{self, Seen};
use crate::names;
use crate::queue::DeviceQueue;
use crate::table::{PlugId, Table};
use crate::worker::Plugged;
use obsbot_device::contract::Bus;
use obsbot_proto::Description;
use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// The longest sleep between two looks at `stop` (5.3, 5.9).
const STEP: Duration = Duration::from_millis(50);
/// How often the shutdown looks at the workers.
const JOIN_POLL: Duration = Duration::from_millis(10);

/// Starts the worker of a plugged supported device.
pub type Spawner = Box<dyn Fn(Plugged) -> std::io::Result<JoinHandle<()>> + Send>;

struct Known {
    seen: Seen,
    plug: PlugId,
    queue: Option<Arc<DeviceQueue>>,
}

pub struct Registry {
    bus: Arc<dyn Bus>,
    table: Arc<Table>,
    timing: Timing,
    spawn: Spawner,
    known: Vec<Known>,
    next: PlugId,
    workers: Vec<(PlugId, JoinHandle<()>)>,
    /// The plugs ended for a lease that is not ready yet, with the leased path (M5 5).
    ending: Vec<(String, PlugId)>,
}

impl Registry {
    pub fn new(bus: Arc<dyn Bus>, table: Arc<Table>, timing: Timing, spawn: Spawner) -> Registry {
        Registry {
            bus,
            table,
            timing,
            spawn,
            known: Vec::new(),
            next: 1,
            workers: Vec::new(),
            ending: Vec::new(),
        }
    }

    /// Applies the leases (M5 5) and returns their paths. For a lease that is not ready, every
    /// known supported enumeration at its path is forgotten: its entry goes to the lease, then
    /// its queue is ended. Once none of their workers runs any more, the lease is ready and its
    /// reader replies. An unsupported enumeration at the path stays as it is.
    pub fn leases(&mut self) -> BTreeSet<String> {
        let leases = self.table.leases();
        let paths: BTreeSet<String> = leases.iter().map(|(p, _, _)| p.clone()).collect();
        self.ending.retain(|(p, _)| paths.contains(p));
        for (path, serial, ready) in leases {
            if ready {
                continue;
            }
            let mut i = 0;
            while i < self.known.len() {
                if self.known[i].seen.path == path && self.known[i].queue.is_some() {
                    let k = self.known.remove(i);
                    self.table.lease_entry(k.plug);
                    if let Some(q) = k.queue {
                        q.end();
                    }
                    self.ending.push((path.clone(), k.plug));
                } else {
                    i += 1;
                }
            }
            self.workers.retain(|(_, h)| !h.is_finished());
            let running = self
                .ending
                .iter()
                .any(|(p, plug)| *p == path && self.workers.iter().any(|(w, _)| w == plug));
            if !running {
                self.ending.retain(|(p, _)| *p != path);
                self.table.lease_ready(&path, serial);
            }
        }
        paths
    }

    /// One enumeration pass; returns the plugs of the supported devices it added. With
    /// `startup`, each of them joins the set every `hello` waits for (5.2), before its worker
    /// starts.
    pub fn scan(&mut self, startup: bool) -> Vec<PlugId> {
        // M5 5: nothing at a leased path is plugged, unplugged, read or identified, whatever
        // device number comes and goes there.
        let leased = self.leases();
        let found: Vec<_> = self
            .bus
            .scan()
            .into_iter()
            .filter(|f| !leased.contains(&f.usb.path))
            .collect();
        let compared: Vec<usize> = (0..self.known.len())
            .filter(|&i| !leased.contains(&self.known[i].seen.path))
            .collect();
        let seens: Vec<Seen> = compared
            .iter()
            .map(|&i| self.known[i].seen.clone())
            .collect();
        let d = hotplug::diff(&seens, &found);
        // A removal is its own `devices` event before any event that adds an entry under the
        // same id (4.1 Events).
        for &j in d.gone.iter().rev() {
            let k = self.known.remove(compared[j]);
            self.table.unplug(k.plug);
            if let Some(q) = k.queue {
                q.end();
            }
        }
        let mut added = Vec::new();
        for &i in &d.new {
            let plug = self.next;
            self.next += 1;
            let f = found[i].clone();
            let seen = Seen::of(&f);
            let Some(model) = f.model else {
                self.table
                    .plug_unsupported(plug, names::unsupported_device(&f));
                self.known.push(Known {
                    seen,
                    plug,
                    queue: None,
                });
                continue;
            };
            let q = DeviceQueue::new();
            let device = names::supported_device(
                &f,
                model,
                Description::default(),
                &obsbot_proto::port_id(&f.usb.path),
                None,
                None,
            );
            self.table.plug_hidden(plug, model, device, q.clone());
            if startup {
                self.table.startup(&[plug]);
            }
            let path = f.usb.path.clone();
            let plugged = Plugged {
                plug,
                found: f,
                model,
                bus: self.bus.clone(),
                table: self.table.clone(),
                queue: q.clone(),
                timing: self.timing,
            };
            match (self.spawn)(plugged) {
                Ok(h) => self.workers.push((plug, h)),
                Err(e) => {
                    eprintln!("obsbot4linuxd: cannot start the worker of {path}: {e}");
                    self.table.unplug(plug);
                }
            }
            self.known.push(Known {
                seen,
                plug,
                queue: Some(q),
            });
            added.push(plug);
        }
        added
    }

    /// Scans every `timing.scan` until `stop` is set, then shuts the workers down and joins
    /// them, at most `timing.request_deadline` long.
    pub fn run(mut self, stop: Arc<AtomicBool>, fatal: Arc<Fatal>) {
        let _ = fatal;
        'scanning: loop {
            let until = Instant::now() + self.timing.scan;
            loop {
                if stop.load(Ordering::SeqCst) {
                    break 'scanning;
                }
                // A lease is taken up within one step, not at the next scan (M5 5).
                self.leases();
                let left = until.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    break;
                }
                std::thread::sleep(left.min(STEP));
            }
            self.scan(false);
            self.workers.retain(|(_, h)| !h.is_finished());
        }
        for k in &self.known {
            if let Some(q) = &k.queue {
                q.shutdown();
            }
        }
        let limit = Instant::now() + self.timing.request_deadline + Duration::from_secs(1);
        while Instant::now() < limit && self.workers.iter().any(|(_, h)| !h.is_finished()) {
            std::thread::sleep(JOIN_POLL);
        }
        for (_, h) in self.workers {
            if h.is_finished() {
                let _ = h.join();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use obsbot_device::models::fake::{FakeBus, KEYS};
    use std::sync::Mutex;
    use std::time::Duration;

    type Started = Arc<Mutex<Vec<(PlugId, Arc<DeviceQueue>)>>>;

    fn registry(bus: Arc<FakeBus>, table: Arc<Table>) -> (Registry, Started) {
        let started = Arc::new(Mutex::new(Vec::new()));
        let seen = started.clone();
        let spawn: Spawner = Box::new(move |p: Plugged| {
            seen.lock().unwrap().push((p.plug, p.queue.clone()));
            Ok(std::thread::spawn(|| ()))
        });
        let bus: Arc<dyn Bus> = bus;
        let timing = crate::Timing {
            scan: Duration::from_millis(100),
            ..crate::Timing::SPEC
        };
        (Registry::new(bus, table, timing, spawn), started)
    }

    #[test]
    fn the_first_scan_lists_the_unsupported_device_and_starts_two_workers() {
        let bus = Arc::new(FakeBus::new(&KEYS).unwrap());
        let table = Arc::new(Table::new("t"));
        let (mut reg, started) = registry(bus.clone(), table.clone());
        assert_eq!(reg.scan(true), [1, 2]);
        assert_eq!(
            started
                .lock()
                .unwrap()
                .iter()
                .map(|s| s.0)
                .collect::<Vec<_>>(),
            [1, 2]
        );
        let listed: Vec<String> = table.devices().iter().map(|d| d.id.clone()).collect();
        assert_eq!(
            listed,
            ["port:9-3"],
            "supported devices wait for their workers"
        );
        assert_eq!(
            reg.scan(false),
            Vec::<PlugId>::new(),
            "an unchanged scan does nothing"
        );
        assert!(bus.ops("port:9-3").is_empty());
    }

    #[test]
    fn an_unplug_ends_the_worker_and_a_new_device_number_starts_a_new_one() {
        let bus = Arc::new(FakeBus::new(&KEYS).unwrap());
        let table = Arc::new(Table::new("t"));
        let (mut reg, started) = registry(bus.clone(), table.clone());
        reg.scan(true);
        let first = started.lock().unwrap()[0].1.clone();
        bus.unplug("sn:FAKEA0000001").unwrap();
        bus.plug("fake-a").unwrap();
        assert_eq!(reg.scan(false), [4], "a new plug for the new enumeration");
        assert!(first.is_ended(), "the old worker is told to end");
        bus.unplug("port:9-3").unwrap();
        reg.scan(false);
        assert!(
            table.devices().is_empty(),
            "the unsupported entry is removed"
        );
    }

    #[test]
    fn run_ends_when_stopped_and_shuts_the_workers_down() {
        let bus = Arc::new(FakeBus::new(&KEYS).unwrap());
        let table = Arc::new(Table::new("t"));
        let (mut reg, started) = registry(bus, table);
        reg.scan(true);
        let stop = Arc::new(AtomicBool::new(true));
        reg.run(stop, crate::daemon::Fatal::new());
        assert!(started.lock().unwrap().iter().all(|(_, q)| q.is_shutdown()));
    }

    /// M5 5: a lease takes the enumeration at its path out of the registry: its entry goes to
    /// the lease and its queue is ended, the lease is ready only once its worker has finished,
    /// and nothing at the path is plugged while it is leased. After the lease the device at
    /// the path is a new plug-in.
    #[test]
    fn a_lease_ends_the_worker_at_its_path_and_waits_for_it() {
        let bus = Arc::new(FakeBus::new(&KEYS).unwrap());
        let table = Arc::new(Table::new("t"));
        let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
        let release_rx = Arc::new(Mutex::new(release_rx));
        let started: Started = Arc::new(Mutex::new(Vec::new()));
        let seen = started.clone();
        let spawn: Spawner = Box::new(move |p: Plugged| {
            seen.lock().unwrap().push((p.plug, p.queue.clone()));
            let rx = release_rx.clone();
            let first = p.plug == 1;
            Ok(std::thread::spawn(move || {
                // fake-a's worker ends only when the test lets it.
                if first {
                    let _ = rx.lock().unwrap().recv();
                }
            }))
        });
        let timing = crate::Timing {
            scan: Duration::from_millis(100),
            ..crate::Timing::SPEC
        };
        let mut reg = Registry::new(bus.clone(), table.clone(), timing, spawn);
        reg.scan(true);
        let a = started.lock().unwrap()[0].1.clone();

        let t = table.clone();
        let lease = std::thread::spawn(move || {
            t.lease(
                7,
                "updater 1.0",
                "9-1",
                Instant::now() + Duration::from_secs(10),
            )
        });
        while table.leases().is_empty() {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(reg.leases().into_iter().collect::<Vec<_>>(), ["9-1"]);
        assert!(a.is_ended(), "the queue at the leased path is ended");
        std::thread::sleep(Duration::from_millis(100));
        reg.leases();
        assert!(!lease.is_finished(), "no reply while the worker still runs");
        release_tx.send(()).unwrap();
        let until = Instant::now() + Duration::from_secs(5);
        while !lease.is_finished() && Instant::now() < until {
            reg.leases();
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(lease.join().unwrap(), Ok(()));

        bus.unplug("sn:FAKEA0000001").unwrap();
        reg.scan(false);
        bus.plug("fake-a").unwrap();
        assert_eq!(reg.scan(false), Vec::<PlugId>::new(), "nothing is plugged");
        assert_eq!(started.lock().unwrap().len(), 2, "no worker started");

        table.release(7);
        assert_eq!(reg.scan(false), [4], "a new plug-in after the lease");
        assert_eq!(
            bus.ops("port:9-3"),
            [],
            "the unsupported device never gets anything"
        );
    }
}
