/// Where an Agent's name stands: not yet settled, settled, or named by Automatic naming with
/// Claude Code's first session title still free to rename it once (A9).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Naming {
    Open,
    TitlePending,
    Settled,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Resume {
    Fresh,
    Cold,
    Seen,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum DoorInterrupt {
    Absent,
    Pending,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum SideChannel {
    Open,
    Tripped,
}
