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
    /// The running workers, each with the USB path of its enumeration.
    workers: Vec<(PlugId, String, JoinHandle<()>)>,
    /// The plugs ended for a lease, with the leased path (M5 5), kept until their worker has
    /// finished, whether or not the lease still exists: nothing at such a path is plugged
    /// before, so a device never has two workers.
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
    /// its queue is ended. Once no worker at the path runs any more (also one of an
    /// enumeration unplugged just before), the lease is ready and its reader replies. An
    /// unsupported enumeration at the path stays as it is.
    pub fn leases(&mut self) -> BTreeSet<String> {
        let leases = self.table.leases();
        let paths: BTreeSet<String> = leases.iter().map(|(p, _, _)| p.clone()).collect();
        self.prune();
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
            self.prune();
            // Every known supported enumeration at the path was forgotten above and none is
            // plugged there while leased, so each worker at the path is one that ends.
            if !self.workers.iter().any(|(_, p, _)| *p == path) {
                self.table.lease_ready(&path, serial);
            }
        }
        paths
    }

    /// Forgets the finished workers, and the ended plugs whose worker has finished.
    fn prune(&mut self) {
        self.workers.retain(|(_, _, h)| !h.is_finished());
        let workers = &self.workers;
        self.ending
            .retain(|(_, plug)| workers.iter().any(|(w, _, _)| w == plug));
    }

    /// One enumeration pass; returns the plugs of the supported devices it added. With
    /// `startup`, each of them joins the set every `hello` waits for (5.2), before its worker
    /// starts.
    pub fn scan(&mut self, startup: bool) -> Vec<PlugId> {
        // M5 5: nothing at a leased path is plugged, unplugged, read or identified, whatever
        // device number comes and goes there. Nor is anything at a path whose ended worker
        // still runs after its lease is gone, e.g. timed out (one worker per device).
        let mut leased = self.leases();
        leased.extend(self.ending.iter().map(|(p, _)| p.clone()));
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
                Ok(h) => self.workers.push((plug, path, h)),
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
            self.workers.retain(|(_, _, h)| !h.is_finished());
        }
        for k in &self.known {
            if let Some(q) = &k.queue {
                q.shutdown();
            }
        }
        let limit = Instant::now() + self.timing.request_deadline + Duration::from_secs(1);
        while Instant::now() < limit && self.workers.iter().any(|(_, _, h)| !h.is_finished()) {
            std::thread::sleep(JOIN_POLL);
        }
        for (_, _, h) in self.workers {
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
    use obsbot_proto::ErrorCode;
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
    /// A registry whose first worker (fake-a's, plug 1) ends only once the sender is used.
    fn held(
        bus: Arc<FakeBus>,
        table: Arc<Table>,
    ) -> (Registry, Started, std::sync::mpsc::Sender<()>) {
        let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
        let release_rx = Arc::new(Mutex::new(release_rx));
        let started: Started = Arc::new(Mutex::new(Vec::new()));
        let seen = started.clone();
        let spawn: Spawner = Box::new(move |p: Plugged| {
            seen.lock().unwrap().push((p.plug, p.queue.clone()));
            let rx = release_rx.clone();
            let first = p.plug == 1;
            Ok(std::thread::spawn(move || {
                if first {
                    let _ = rx.lock().unwrap().recv();
                }
            }))
        });
        let timing = crate::Timing {
            scan: Duration::from_millis(100),
            ..crate::Timing::SPEC
        };
        (
            Registry::new(bus, table, timing, spawn),
            started,
            release_tx,
        )
    }

    /// Calls `leases` until the lease call `lease` has returned, at most 5 s.
    fn until_answered<T>(reg: &mut Registry, lease: &std::thread::JoinHandle<T>) {
        let until = Instant::now() + Duration::from_secs(5);
        while !lease.is_finished() && Instant::now() < until {
            reg.leases();
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn a_lease_ends_the_worker_at_its_path_and_waits_for_it() {
        let bus = Arc::new(FakeBus::new(&KEYS).unwrap());
        let table = Arc::new(Table::new("t"));
        let (mut reg, started, release_tx) = held(bus.clone(), table.clone());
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
        until_answered(&mut reg, &lease);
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

    /// Review of #409: when a lease times out because the worker at its path hangs in a camera
    /// operation, nothing at the path is plugged until that worker has finished, so the device
    /// never has two workers.
    #[test]
    fn after_a_timed_out_lease_the_path_waits_for_the_hung_worker() {
        let bus = Arc::new(FakeBus::new(&KEYS).unwrap());
        let table = Arc::new(Table::new("t"));
        let (mut reg, started, release_tx) = held(bus.clone(), table.clone());
        reg.scan(true);

        let t = table.clone();
        let lease = std::thread::spawn(move || {
            t.lease(
                7,
                "updater 1.0",
                "9-1",
                Instant::now() + Duration::from_millis(200),
            )
        });
        until_answered(&mut reg, &lease);
        assert_eq!(lease.join().unwrap().unwrap_err().0, ErrorCode::Camera);
        assert!(table.leases().is_empty(), "no lease is held");

        assert_eq!(
            reg.scan(false),
            Vec::<PlugId>::new(),
            "no second worker while the first still runs"
        );
        assert_eq!(started.lock().unwrap().len(), 2);

        release_tx.send(()).unwrap();
        let until = Instant::now() + Duration::from_secs(5);
        let mut added = Vec::new();
        while added.is_empty() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(10));
            added = reg.scan(false);
        }
        assert_eq!(added, [4], "a new plug-in once the old worker has finished");
    }

    /// Review of #409: a lease is ready only once every worker at its path has ended, also the
    /// one of an enumeration that a scan unplugged just before the lease.
    #[test]
    fn a_lease_waits_for_the_worker_of_an_enumeration_unplugged_before_it() {
        let bus = Arc::new(FakeBus::new(&KEYS).unwrap());
        let table = Arc::new(Table::new("t"));
        let (mut reg, _started, release_tx) = held(bus.clone(), table.clone());
        reg.scan(true);
        bus.unplug("sn:FAKEA0000001").unwrap();
        reg.scan(false);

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
        reg.leases();
        std::thread::sleep(Duration::from_millis(100));
        reg.leases();
        assert!(
            !lease.is_finished(),
            "no reply while the old worker still runs"
        );
        release_tx.send(()).unwrap();
        until_answered(&mut reg, &lease);
        assert_eq!(lease.join().unwrap(), Ok(()));
    }
}
