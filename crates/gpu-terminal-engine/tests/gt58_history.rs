use std::fmt::Write as _;

use gpu_terminal_engine::{
    EngineError, FontConfig, GpuTerminal, Size, TerminalEngineEvent, default_theme_palette,
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

const PRINTED: u32 = 12_000;

fn plain(cols: u16, _line: u32) -> String {
    "x".repeat(usize::from(cols))
}

fn colored(cols: u16, line: u32) -> String {
    (0..cols / 8).fold(String::new(), |mut text, word| {
        let (red, green, blue) = (word * 5 % 256, line % 256, line / 256);
        let _ = write!(text, "\x1b[38;2;{red};{green};{blue}mw{line:06} ");
        text
    })
}

fn rows_kept(cols: u16, print: fn(u16, u32) -> String) -> Result<usize, EngineError> {
    let size = Size { cols, rows: 40 };
    let terminal = GpuTerminal::new_headless(size, FontConfig::default(), default_theme_palette())?;
    let output = (0..PRINTED).fold(String::new(), |mut output, line| {
        let _ = write!(output, "{}\r\n", print(cols, line));
        output
    });
    let mut session = terminal.session();
    session.write(output.as_bytes());
    let ranges = session
        .scroll(-1)
        .into_iter()
        .filter_map(|event| match event {
            TerminalEngineEvent::Scroll(range) => Some(range.total_rows),
            _ => None,
        });
    Ok(ranges.max().unwrap_or(0))
}

#[test]
fn gt58_a_wide_terminal_keeps_the_history_the_web_path_keeps() -> TestResult {
    for cols in [80, 150, 300] {
        let kept = rows_kept(cols, plain)?;
        assert!(kept >= 9_500, "{cols} columns kept {kept} rows");
    }
    let kept = rows_kept(150, colored)?;
    assert!(kept >= 9_500, "150 colored columns kept {kept} rows");
    let bounded = rows_kept(300, colored)?;
    assert!(bounded < 9_500, "300 colored columns kept {bounded} rows");
    Ok(())
}
