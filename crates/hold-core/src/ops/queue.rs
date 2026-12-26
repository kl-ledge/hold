//! The queue's rule (spec, « La file d'attente », decision 12): an operation holds the
//! physical disks of its source and destination; it starts as soon as no operation under
//! way holds one of its disks, so that operations on different disks run together. All that
//! goes through the network takes one lane: one network operation at a time. « File
//! d'attente » puts an operation behind every one already there, its disks free or not. One that
//! waits for an answer nobody may give soon (an agent's) holds nothing meanwhile ([`Queue::ask`]).
//!
//! Pure: which operation starts when another one ends. The threads are `hold-engine`'s; the
//! disks of a path are found by `hold-win` and given here as [`Lanes`].

use super::request::OpId;
use crate::remote::ConnectionId;

/// The lanes an operation holds.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Lanes {
    /// The physical disks it reads or writes (`hold-win`'s disk numbers).
    pub disks: Vec<u32>,
    /// It goes through the network by a UNC path (SMB): one such operation at a time.
    pub network: bool,
    /// The remote connections it reads or writes (SFTP, FTP, S3): each is its own lane, one
    /// operation at a time per connection, two connections together (decision 8 of the remote
    /// sources).
    pub connections: Vec<ConnectionId>,
}

impl Lanes {
    /// Whether two operations cannot run together.
    pub fn clash(&self, other: &Lanes) -> bool {
        (self.network && other.network)
            || self.disks.iter().any(|d| other.disks.contains(d))
            || self.connection_with(other).is_some()
    }

    /// A connection both hold.
    fn connection_with(&self, other: &Lanes) -> Option<ConnectionId> {
        self.connections
            .iter()
            .copied()
            .find(|c| other.connections.contains(c))
    }
}

/// Why an operation waits, for its card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaitReason {
    /// The same disk as a copy or a move under way, or put in the queue: « après la copie en
    /// cours ».
    AfterCurrent,
    /// The same, when nothing it waits for copies (a test, a compression, a deletion): « après
    /// l'opération en cours ».
    AfterOther,
    /// Behind another network operation: « réseau, une copie à la fois ».
    Network,
    /// Behind another operation on the same remote connection: « vps-prod, une copie à la
    /// fois » ([`WaitReason::text_named`]).
    Connection(ConnectionId),
    /// The person's, behind agents' operations only: « après une opération d'un agent ». Their
    /// copies window does not show those.
    AfterAgent,
}

impl WaitReason {
    /// The card's detail, `name` giving a connection's name (`None`: removed meanwhile, its
    /// identifier is said).
    pub fn text_named(self, name: impl Fn(ConnectionId) -> Option<String>) -> String {
        match self {
            WaitReason::Connection(id) => {
                let name = name(id).unwrap_or_else(|| id.to_string());
                format!("{name}, une copie à la fois")
            }
            other => other.text().to_string(),
        }
    }

    /// The card's detail; a connection's says its identifier: [`WaitReason::text_named`]
    /// says its name.
    pub fn text(self) -> &'static str {
        match self {
            WaitReason::Connection(_) => "une copie à la fois",
            WaitReason::AfterCurrent => "après la copie en cours",
            WaitReason::AfterOther => "après l'opération en cours",
            WaitReason::Network => "réseau, une copie à la fois",
            WaitReason::AfterAgent => "après une opération d'un agent",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Waiting,
    Running,
    /// Paused: it keeps its lanes.
    Paused,
    /// Stopped on a question: it holds nothing, and nothing waits for it.
    Asking,
}

#[derive(Debug, Clone)]
struct Item {
    id: OpId,
    /// `None` until the disks are known: it cannot start, and holds nothing.
    lanes: Option<Lanes>,
    state: State,
    /// It is a copy for the person (a move too): what waits for it says so.
    copy: bool,
    /// An agent's.
    agents: bool,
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
    /// operation already there. `copy`: it copies or moves ([`Work::copies`](super::Work::copies)).
    pub fn add(&mut self, id: OpId, queued: bool, copy: bool) {
        let behind = if queued {
            let items = self.items.iter().filter(|i| i.state != State::Asking);
            items.map(|i| i.id).collect()
        } else {
            Vec::new()
        };
        self.items.push(Item {
            id,
            lanes: None,
            state: State::Waiting,
            copy,
            agents: false,
            behind,
        });
    }

    /// Operation `id` is an agent's.
    pub fn set_agents(&mut self, id: OpId) {
        if let Some(i) = self.items.iter_mut().find(|i| i.id == id) {
            i.agents = true;
        }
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
        let after = |copy: bool| match copy {
            true => WaitReason::AfterCurrent,
            false => WaitReason::AfterOther,
        };
        let behind = || (self.items.iter()).filter(|i| item.behind.contains(&i.id));
        if behind().next().is_some() {
            return Some(match !item.agents && behind().all(|i| i.agents) {
                true => WaitReason::AfterAgent,
                false => after(behind().any(|i| i.copy)),
            });
        }
        // what holds its lanes: those under way, and those waiting before it (first come,
        // first served on a lane)
        let holds = |(j, other): &(usize, &Item)| {
            let theirs = other.lanes.as_ref();
            *j != at
                && match other.state {
                    State::Running | State::Paused => true,
                    State::Waiting => *j < at,
                    State::Asking => false,
                }
                && theirs.is_some_and(|theirs| lanes.clash(theirs))
        };
        let (mut network, mut disk, mut agents) = (false, None, !item.agents);
        let mut connection = None;
        for (_, other) in self.items.iter().enumerate().filter(holds) {
            agents &= other.agents;
            let theirs = other.lanes.as_ref();
            if theirs.is_some_and(|t| lanes.disks.iter().any(|d| t.disks.contains(d))) {
                disk = Some(disk.unwrap_or(false) || other.copy);
            } else if let Some(c) = theirs.and_then(|t| lanes.connection_with(t)) {
                connection = connection.or(Some(c));
            } else {
                network = true;
            }
        }
        // (the same disk says so before the network, the network before a connection)
        let why = disk
            .map(after)
            .or(network.then_some(WaitReason::Network))
            .or(connection.map(WaitReason::Connection))?;
        Some(if agents { WaitReason::AfterAgent } else { why })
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

    /// Operation `id`, under way, waits for an answer: its lanes are free, and those put behind it
    /// no longer wait for it. Then call [`start_ready`](Self::start_ready).
    pub fn ask(&mut self, id: OpId) {
        if self.set_state(id, State::Running, State::Asking) {
            for item in &mut self.items {
                item.behind.retain(|b| *b != id);
            }
        }
    }

    /// Operation `id` has its answer: it waits for its lanes again, at the place it had. Then call
    /// [`start_ready`](Self::start_ready), which gives it when it can go on.
    pub fn answered(&mut self, id: OpId) {
        self.set_state(id, State::Asking, State::Waiting);
    }

    /// Operation `id`, begun, is asked to stop, whether it asks or waits to go on: it does not start
    /// again, and has its lanes until it is over.
    pub fn stopping(&mut self, id: OpId) {
        for from in [State::Asking, State::Waiting] {
            self.set_state(id, from, State::Running);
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

    /// The copies for the person, waiting or under way, that go through connection `id`.
    pub fn copies_on(&self, id: ConnectionId) -> usize {
        self.copy_ids_on(id).len()
    }

    /// Those copies, by their operation.
    pub fn copy_ids_on(&self, id: ConnectionId) -> Vec<OpId> {
        let on = |i: &&Item| {
            i.lanes
                .as_ref()
                .is_some_and(|l| l.connections.contains(&id))
        };
        (self.items.iter().filter(|i| i.copy).filter(on))
            .map(|i| i.id)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn disks(d: &[u32]) -> Lanes {
        Lanes {
            disks: d.to_vec(),
            network: false,
            connections: Vec::new(),
        }
    }

    fn net(d: &[u32]) -> Lanes {
        Lanes {
            disks: d.to_vec(),
            network: true,
            connections: Vec::new(),
        }
    }

    fn queue(ops: &[(u64, Lanes, bool)]) -> Queue {
        let mut q = Queue::default();
        for (id, lanes, queued) in ops {
            q.add(OpId(*id), *queued, true);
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
        q.add(OpId(3), false, true);
        q.set_lanes(OpId(3), disks(&[1]));
        assert!(
            q.start_ready().is_empty(),
            "disk 1 is free, but 2 waits for it first"
        );
    }

    #[test]
    fn unknown_lanes_cannot_start_and_hold_nothing() {
        let mut q = Queue::default();
        q.add(OpId(1), false, true);
        q.add(OpId(2), false, true);
        q.set_lanes(OpId(2), disks(&[0]));
        assert_eq!(q.start_ready(), [OpId(2)]);
        q.set_lanes(OpId(1), disks(&[0]));
        assert!(q.start_ready().is_empty());
    }

    /// What it waits for says the words: a copy or not.
    #[test]
    fn what_waits_for_no_copy_does_not_say_so() {
        let mut q = Queue::default();
        for (id, queued, copy) in [(1, false, false), (2, false, false), (3, true, true)] {
            q.add(OpId(id), queued, copy);
            q.set_lanes(OpId(id), disks(&[0]));
        }
        assert_eq!(q.start_ready(), [OpId(1)]);
        assert_eq!(q.wait_reason(OpId(2)), Some(WaitReason::AfterOther));
        assert_eq!(q.wait_reason(OpId(3)), Some(WaitReason::AfterOther));
        assert_eq!(WaitReason::AfterOther.text(), "après l'opération en cours");
        // a copy among those it waits for
        q.add(OpId(4), false, false);
        q.set_lanes(OpId(4), disks(&[0]));
        assert_eq!(q.wait_reason(OpId(4)), Some(WaitReason::AfterCurrent));
        q.add(OpId(5), true, false);
        q.set_lanes(OpId(5), disks(&[9]));
        assert_eq!(q.wait_reason(OpId(5)), Some(WaitReason::AfterCurrent));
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

    fn remote(c: &[u32]) -> Lanes {
        Lanes {
            connections: c.iter().map(|n| ConnectionId::Saved(*n)).collect(),
            ..Lanes::default()
        }
    }

    #[test]
    fn one_operation_at_a_time_per_connection_two_connections_together() {
        let mut q = queue(&[
            (1, remote(&[1]), false),
            (2, remote(&[1]), false),
            (3, remote(&[2]), false),
        ]);
        assert_eq!(q.start_ready(), [OpId(1), OpId(3)]);
        let why = q.wait_reason(OpId(2)).unwrap();
        assert_eq!(why, WaitReason::Connection(ConnectionId::Saved(1)));
        let names = |id| (id == ConnectionId::Saved(1)).then(|| "vps-prod".to_string());
        assert_eq!(why.text_named(names), "vps-prod, une copie à la fois");
        assert_eq!(why.text_named(|_| None), "c1, une copie à la fois");
        q.remove(OpId(1));
        assert_eq!(q.start_ready(), [OpId(2)]);
        // a connection and a UNC path do not share the network lane; a copy from a connection to a
        // local disk holds both
        let mut both = remote(&[1]);
        both.disks = vec![0];
        let mut q = queue(&[
            (1, net(&[5]), false),
            (2, both, false),
            (3, disks(&[0]), false),
        ]);
        assert_eq!(q.start_ready(), [OpId(1), OpId(2)]);
        assert_eq!(q.wait_reason(OpId(3)), Some(WaitReason::AfterCurrent));
    }

    #[test]
    fn the_copies_on_a_connection_are_counted_waiting_or_under_way() {
        let mut q = queue(&[
            (1, remote(&[1]), false),
            (2, remote(&[1]), false),
            (3, remote(&[2]), false),
        ]);
        q.add(OpId(4), false, false);
        q.set_lanes(OpId(4), remote(&[1]));
        q.start_ready();
        assert_eq!(q.copies_on(ConnectionId::Saved(1)), 2, "not a deletion");
        assert_eq!(q.copies_on(ConnectionId::Saved(2)), 1);
        assert_eq!(q.copies_on(ConnectionId::Saved(3)), 0);
    }

    #[test]
    fn queued_goes_behind_all() {
        let mut q = queue(&[(1, disks(&[0]), false), (2, disks(&[1]), false)]);
        assert_eq!(q.start_ready(), [OpId(1), OpId(2)]);
        q.add(OpId(3), true, true);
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
        q.add(OpId(4), false, true);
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

    /// The person does not see the agents' operations beside theirs: what they wait for is said.
    #[test]
    fn behind_an_agent_s_operation_the_person_s_says_so() {
        let mut q = queue(&[(1, disks(&[0]), false), (2, disks(&[0]), false)]);
        q.set_agents(OpId(1));
        q.start_ready();
        assert_eq!(q.wait_reason(OpId(2)), Some(WaitReason::AfterAgent));
        assert_eq!(
            WaitReason::AfterAgent.text(),
            "après une opération d'un agent"
        );
        // behind one of the person's too, that one is said; an agent's own has the words of all
        q.add(OpId(3), false, true);
        q.set_lanes(OpId(3), disks(&[0]));
        assert_eq!(q.wait_reason(OpId(3)), Some(WaitReason::AfterCurrent));
        q.set_agents(OpId(2));
        assert_eq!(q.wait_reason(OpId(2)), Some(WaitReason::AfterCurrent));
        // put in the queue, and over the network
        let mut q = queue(&[(1, net(&[0]), false), (2, net(&[1]), false)]);
        q.set_agents(OpId(1));
        q.start_ready();
        assert_eq!(q.wait_reason(OpId(2)), Some(WaitReason::AfterAgent));
        q.remove(OpId(2));
        q.add(OpId(4), true, true);
        q.set_lanes(OpId(4), disks(&[7]));
        assert_eq!(q.wait_reason(OpId(4)), Some(WaitReason::AfterAgent));
    }

    /// One that asks gives back its disks, and lets go those put behind it.
    #[test]
    fn asking_frees_the_disk() {
        let mut q = queue(&[
            (1, disks(&[0]), false),
            (2, disks(&[0]), false),
            (3, disks(&[5]), true),
        ]);
        assert_eq!(q.start_ready(), [OpId(1)]);
        q.ask(OpId(1));
        assert!(!q.is_waiting(OpId(1)) && q.contains(OpId(1)));
        assert_eq!(q.wait_reason(OpId(1)), None);
        assert_eq!(q.start_ready(), [OpId(2)]);
        q.remove(OpId(2));
        assert_eq!(q.start_ready(), [OpId(3)], "behind 2 only, no longer 1");
        // put in the queue while it asks: not behind it either
        q.add(OpId(4), true, true);
        q.set_lanes(OpId(4), disks(&[0]));
        q.remove(OpId(3));
        assert_eq!(q.start_ready(), [OpId(4)]);
        // only one under way asks
        q.add(OpId(5), false, true);
        q.set_lanes(OpId(5), disks(&[0]));
        q.ask(OpId(5));
        assert!(q.is_waiting(OpId(5)));
    }

    #[test]
    fn answered_waits_for_its_disk_again() {
        let mut q = queue(&[(1, disks(&[0]), false), (2, disks(&[0]), false)]);
        q.start_ready();
        q.ask(OpId(1));
        assert_eq!(q.start_ready(), [OpId(2)]);
        q.answered(OpId(1));
        assert!(q.is_waiting(OpId(1)));
        assert!(q.start_ready().is_empty(), "2 goes on");
        assert_eq!(q.wait_reason(OpId(1)), Some(WaitReason::AfterCurrent));
        // its place is before those that came since
        q.add(OpId(3), false, true);
        q.set_lanes(OpId(3), disks(&[0]));
        q.remove(OpId(2));
        assert_eq!(q.start_ready(), [OpId(1)]);
        assert!(q.is_waiting(OpId(3)));
        q.answered(OpId(1));
        assert!(!q.is_waiting(OpId(1)), "it asked nothing");
    }

    /// Stopped, it has its disks until its thread is over.
    #[test]
    fn stopped_on_a_question_it_does_not_start_again() {
        for answered in [false, true] {
            let mut q = queue(&[(1, disks(&[0]), false)]);
            q.start_ready();
            q.ask(OpId(1));
            if answered {
                q.answered(OpId(1));
            }
            q.stopping(OpId(1));
            q.add(OpId(2), false, true);
            q.set_lanes(OpId(2), disks(&[0]));
            assert!(q.start_ready().is_empty());
            q.remove(OpId(1));
            assert_eq!(q.start_ready(), [OpId(2)]);
        }
    }
}
