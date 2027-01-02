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
pub(crate) enum Preface {
    DoorInterrupt,
    Slept,
}

impl Preface {
    pub(crate) fn text(self) -> &'static str {
        match self {
            Self::DoorInterrupt => {
                "Interrupted by a Door, not the user. This text is the go-ahead."
            }
            Self::Slept => {
                "roundup slept your idle program; the user did not interrupt you. Go on with your order."
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum SideChannel {
    Open,
    Tripped,
}

#[derive(PartialEq, Eq)]
pub(super) enum Turns {
    Unprompted,
    Prompted,
}
