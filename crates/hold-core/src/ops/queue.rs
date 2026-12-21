//! The queue's rule (spec, « La file d'attente », decision 12): an operation holds the
//! physical disks of its source and destination; it starts as soon as no operation under
//! way holds one of its disks, so that operations on different disks run together. All that
//! goes through the network takes one lane: one network operation at a time. « File
//! d'attente » puts an operation behind every one already there, its disks free or not.
//!
//! Pure: which operation starts when another one ends. The threads are `hold-engine`'s; the
//! disks of a path are found by `hold-win` and given here as [`Lanes`].

use super::request::OpId;

/// The lanes an operation holds.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Lanes {
    /// The physical disks it reads or writes (`hold-win`'s disk numbers).
    pub disks: Vec<u32>,
    /// It goes through the network.
    pub network: bool,
}

impl Lanes {
    /// Whether two operations cannot run together.
    pub fn clash(&self, other: &Lanes) -> bool {
        (self.network && other.network) || self.disks.iter().any(|d| other.disks.contains(d))
    }
}

/// Why an operation waits, for its card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaitReason {
    /// The same disk as an operation under way, or put in the queue: « après la copie en
    /// cours ».
    AfterCurrent,
    /// Behind another network operation: « réseau, une copie à la fois ».
    Network,
}

impl WaitReason {
    /// The card's detail.
    pub fn text(self) -> &'static str {
        match self {
            WaitReason::AfterCurrent => "après la copie en cours",
            WaitReason::Network => "réseau, une copie à la fois",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Waiting,
    Running,
    /// Paused: it keeps its lanes.
    Paused,
}

#[derive(Debug, Clone)]
struct Item {
    id: OpId,
    /// `None` until the disks are known: it cannot start, and holds nothing.
    lanes: Option<Lanes>,
    state: State,
    /// Put in the queue: the operations it waits for, whatever their disks.
    behind: Vec<OpId>,
}

/// The operations waiting or under way, in the order they came.
#[derive(Debug, Clone, Default)]
pub struct Queue {
    items: Vec<Item>,
}

impl Queue {
    /// A new operation, its lanes not known yet. `queued` (« File d'attente »): behind every
    /// operation already there.
    pub fn add(&mut self, id: OpId, queued: bool) {
        let behind = if queued {
            self.items.iter().map(|i| i.id).collect()
        } else {
            Vec::new()
        };
        self.items.push(Item {
            id,
            lanes: None,
            state: State::Waiting,
            behind,
        });
    }

    /// The lanes of operation `id` are known.
    pub fn set_lanes(&mut self, id: OpId, lanes: Lanes) {
        if let Some(i) = self.items.iter_mut().find(|i| i.id == id) {
            i.lanes = Some(lanes);
        }
    }

    /// Why `item` cannot start now; `None` when it can.
    fn blocked(&self, at: usize) -> Option<WaitReason> {
        let item = &self.items[at];
        let Some(lanes) = &item.lanes else {
            return Some(WaitReason::AfterCurrent);
        };
        if item
            .behind
            .iter()
            .any(|b| self.items.iter().any(|i| i.id == *b))
        {
            return Some(WaitReason::AfterCurrent);
        }
        // what holds its lanes: those under way, and those waiting before it (first come,
        // first served on a lane)
        let mut reason = None;
        for (j, other) in self.items.iter().enumerate() {
            if j == at || (other.state == State::Waiting && j > at) {
                continue;
            }
            let Some(theirs) = &other.lanes else {
                continue;
            };
            if lanes.clash(theirs) {
                let network = lanes.network
                    && theirs.network
                    && !lanes.disks.iter().any(|d| theirs.disks.contains(d));
                let r = if network {
                    WaitReason::Network
                } else {
                    WaitReason::AfterCurrent
                };
                if reason.is_none() || r == WaitReason::AfterCurrent {
                    reason = Some(r);
                }
            }
        }
        reason
    }

    /// Starts every waiting operation that can start, in order; returns them.
    pub fn start_ready(&mut self) -> Vec<OpId> {
        let mut started = Vec::new();
        for at in 0..self.items.len() {
            if self.items[at].state == State::Waiting && self.blocked(at).is_none() {
                self.items[at].state = State::Running;
                started.push(self.items[at].id);
            }
        }
        started
    }

    /// Why operation `id` waits; `None` when it does not (or is not in the queue).
    pub fn wait_reason(&self, id: OpId) -> Option<WaitReason> {
        let at = self.items.iter().position(|i| i.id == id)?;
        (self.items[at].state == State::Waiting)
            .then(|| self.blocked(at))
            .flatten()
    }

    /// Whether operation `id` waits.
    pub fn is_waiting(&self, id: OpId) -> bool {
        self.items
            .iter()
            .any(|i| i.id == id && i.state == State::Waiting)
    }

    /// Pauses a running operation: it keeps its lanes. Returns whether it was running.
    pub fn pause(&mut self, id: OpId) -> bool {
        self.set_state(id, State::Running, State::Paused)
    }

    /// Resumes a paused operation. Returns whether it was paused.
    pub fn resume(&mut self, id: OpId) -> bool {
        self.set_state(id, State::Paused, State::Running)
    }

    fn set_state(&mut self, id: OpId, from: State, to: State) -> bool {
        match self
            .items
            .iter_mut()
            .find(|i| i.id == id && i.state == from)
        {
            Some(i) => {
                i.state = to;
                true
            }
            None => false,
        }
    }

    /// Operation `id` is over (done, failed, cancelled), or a waiting one is cancelled: it
    /// leaves the queue. Then call [`start_ready`](Self::start_ready).
    pub fn remove(&mut self, id: OpId) {
        self.items.retain(|i| i.id != id);
    }

    /// Whether operation `id` is in the queue.
    pub fn contains(&self, id: OpId) -> bool {
        self.items.iter().any(|i| i.id == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn disks(d: &[u32]) -> Lanes {
        Lanes {
            disks: d.to_vec(),
            network: false,
        }
    }

    fn net(d: &[u32]) -> Lanes {
        Lanes {
            disks: d.to_vec(),
            network: true,
        }
    }

    fn queue(ops: &[(u64, Lanes, bool)]) -> Queue {
        let mut q = Queue::default();
        for (id, lanes, queued) in ops {
            q.add(OpId(*id), *queued);
            q.set_lanes(OpId(*id), lanes.clone());
        }
        q
    }

    #[test]
    fn same_disk_waits_other_disks_run_together() {
        let mut q = queue(&[
            (1, disks(&[0, 1]), false),
            (2, disks(&[1]), false),
            (3, disks(&[2, 3]), false),
        ]);
        assert_eq!(q.start_ready(), [OpId(1), OpId(3)]);
        assert_eq!(q.wait_reason(OpId(2)), Some(WaitReason::AfterCurrent));
        q.remove(OpId(3));
        assert!(q.start_ready().is_empty(), "disk 1 is still held");
        q.remove(OpId(1));
        assert_eq!(q.start_ready(), [OpId(2)]);
        assert_eq!(q.wait_reason(OpId(2)), None);
    }

    #[test]
    fn first_come_first_served_on_a_lane() {
        let mut q = queue(&[(1, disks(&[0]), false), (2, disks(&[0, 1]), false)]);
        assert_eq!(q.start_ready(), [OpId(1)]);
        q.add(OpId(3), false);
        q.set_lanes(OpId(3), disks(&[1]));
        assert!(
            q.start_ready().is_empty(),
            "disk 1 is free, but 2 waits for it first"
        );
    }

    #[test]
    fn unknown_lanes_cannot_start_and_hold_nothing() {
        let mut q = Queue::default();
        q.add(OpId(1), false);
        q.add(OpId(2), false);
        q.set_lanes(OpId(2), disks(&[0]));
        assert_eq!(q.start_ready(), [OpId(2)]);
        q.set_lanes(OpId(1), disks(&[0]));
        assert!(q.start_ready().is_empty());
    }

    #[test]
    fn network_one_at_a_time() {
        let mut q = queue(&[(1, net(&[0]), false), (2, net(&[1]), false)]);
        assert_eq!(q.start_ready(), [OpId(1)]);
        assert_eq!(q.wait_reason(OpId(2)), Some(WaitReason::Network));
        assert_eq!(WaitReason::Network.text(), "réseau, une copie à la fois");
        q.remove(OpId(1));
        assert_eq!(q.start_ready(), [OpId(2)]);
        // a network one and a local one on other disks run together
        let mut q = queue(&[(1, net(&[0]), false), (2, disks(&[1]), false)]);
        assert_eq!(q.start_ready(), [OpId(1), OpId(2)]);
    }

    #[test]
    fn queued_goes_behind_all() {
        let mut q = queue(&[(1, disks(&[0]), false), (2, disks(&[1]), false)]);
        assert_eq!(q.start_ready(), [OpId(1), OpId(2)]);
        q.add(OpId(3), true);
        q.set_lanes(OpId(3), disks(&[5]));
        assert!(
            q.start_ready().is_empty(),
            "its disk is free, it waits all the same"
        );
        assert_eq!(q.wait_reason(OpId(3)), Some(WaitReason::AfterCurrent));
        assert_eq!(WaitReason::AfterCurrent.text(), "après la copie en cours");
        q.remove(OpId(1));
        assert!(q.start_ready().is_empty());
        // one that comes after it, not queued, starts on a free disk
        q.add(OpId(4), false);
        q.set_lanes(OpId(4), disks(&[7]));
        assert_eq!(q.start_ready(), [OpId(4)]);
        q.remove(OpId(2));
        assert_eq!(q.start_ready(), [OpId(3)], "4 came after: not waited for");
    }

    #[test]
    fn paused_keeps_lane() {
        let mut q = queue(&[(1, disks(&[0]), false), (2, disks(&[0]), false)]);
        assert_eq!(q.start_ready(), [OpId(1)]);
        assert!(q.pause(OpId(1)));
        assert!(q.start_ready().is_empty(), "paused, it keeps disk 0");
        assert!(!q.pause(OpId(1)), "already paused");
        assert!(q.resume(OpId(1)));
        assert!(!q.resume(OpId(2)), "a waiting one is not paused");
    }

    #[test]
    fn cancel_waiting_removes_it() {
        let mut q = queue(&[(1, disks(&[0]), false), (2, disks(&[0]), false)]);
        q.start_ready();
        assert!(q.is_waiting(OpId(2)));
        q.remove(OpId(2));
        assert!(!q.contains(OpId(2)));
        assert_eq!(q.wait_reason(OpId(2)), None);
    }

    #[test]
    fn wait_reason_texts() {
        let mut q = queue(&[(1, net(&[0]), false), (2, net(&[0]), false)]);
        q.start_ready();
        assert_eq!(
            q.wait_reason(OpId(2)),
            Some(WaitReason::AfterCurrent),
            "the same disk says so before the network"
        );
        assert_eq!(q.wait_reason(OpId(1)), None, "it runs");
    }
}
