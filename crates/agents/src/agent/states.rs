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
