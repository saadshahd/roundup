const SUBMIT_PAUSE: std::time::Duration = std::time::Duration::from_millis(100);

pub fn write_submitted(
    writer: &mut dyn std::io::Write,
    bytes: &[u8],
    accepted: Option<&std::sync::Mutex<bool>>,
) -> std::io::Result<()> {
    let paste = bytes.strip_suffix(b"\r").ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "a Steer's bytes end with the submitting carriage return",
        )
    })?;
    writer.write_all(paste)?;
    writer.flush()?;
    std::thread::sleep(SUBMIT_PAUSE);
    let poisoned = |_| std::io::Error::other("slash-command write gate poisoned");
    let mut accepted = accepted
        .map(|gate| gate.lock().map_err(poisoned))
        .transpose()?;
    writer.write_all(b"\r")?;
    writer.flush()?;
    if let Some(accepted) = &mut accepted {
        **accepted = true;
    }
    Ok(())
}

pub fn interrupt_bytes() -> Vec<u8> {
    vec![0x1b]
}
