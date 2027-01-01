use tokio::time::Duration;

pub const WAITS: [Duration; 3] = [
    Duration::from_secs(1),
    Duration::from_secs(3),
    Duration::from_secs(9),
];

pub const STEADY: Duration = Duration::from_secs(60);

pub const GIVE_UP: u8 = WAITS.len() as u8 + 1;
