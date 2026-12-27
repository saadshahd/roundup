use std::fmt::Write as _;

use gpu_terminal_engine::{FontConfig, GpuTerminal, Size, default_theme_palette};

const LINES: u32 = 11_000;

#[test]
fn gt60_a_compressed_history_holds_a_tenth_of_the_bytes_and_every_line()
-> Result<(), Box<dyn std::error::Error>> {
    let size = Size {
        cols: 200,
        rows: 50,
    };
    let terminal = GpuTerminal::new_headless(size, FontConfig::default(), default_theme_palette())?;
    let output = (0..LINES).fold(String::new(), |mut output, line| {
        let _ = write!(output, "\x1b[3{}mline {line:06}\x1b[0m\r\n", line % 8);
        output
    });
    let mut session = terminal.session();
    session.write(output.as_bytes());
    let _ = session.scroll(-40);
    let (before, screen, place) = (
        session.memory_bytes()?,
        session.serialize(),
        session.scroll_place(),
    );

    while session.compress_step()? {}

    let after = session.memory_bytes()?;
    assert!(after * 10 < before, "{before} bytes became {after}");
    assert!(session.serialize() == screen);
    assert_eq!(session.scroll_place(), place);
    Ok(())
}
