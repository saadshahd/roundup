use std::sync::{Arc, Mutex, PoisonError};

use gpu_terminal_engine::{
    EngineError, FontConfig, GpuTerminal, Size, TerminalEngineEvent, default_theme_palette,
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

struct Program {
    terminal: GpuTerminal,
    copied: Arc<Mutex<Vec<String>>>,
}

fn program(kept: bool) -> Result<Program, EngineError> {
    let terminal = GpuTerminal::new_headless(
        Size { cols: 40, rows: 4 },
        FontConfig::default(),
        default_theme_palette(),
    )?;
    let copied = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&copied);
    terminal
        .session()
        .set_clipboard_writer(Box::new(move |text| {
            sink.lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(text.to_owned());
            kept
        }));
    Ok(Program { terminal, copied })
}

impl Program {
    fn print(&self, bytes: &[u8]) -> String {
        let mut session = self.terminal.session();
        session.write(bytes);
        let answers = session
            .drain_events()
            .into_iter()
            .filter_map(|event| match event {
                TerminalEngineEvent::Input { bytes, .. } => Some(bytes),
                _ => None,
            })
            .flatten()
            .collect::<Vec<u8>>();
        String::from_utf8_lossy(&answers).into_owned()
    }

    fn copied(&self) -> Vec<String> {
        self.copied
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

const WRITE_ABC: &[u8] = b"\x1b]5522;type=write\x07\x1b]5522;type=wdata:mime=dGV4dC9wbGFpbg==;YWJj\x07\x1b]5522;type=wdata\x07";

#[test]
fn gt52_an_osc_52_copy_reaches_the_clipboard_once() -> TestResult {
    let program = program(true)?;
    assert_eq!(program.print("\x1b]52;c;Y2Fmw6k=\x07".as_bytes()), "");
    assert_eq!(program.copied(), ["café"]);
    Ok(())
}

#[test]
fn gt52_a_write_xterm_would_refuse_leaves_the_clipboard() -> TestResult {
    let program = program(true)?;
    for refused in ["p;YWJj", "s;YWJj", ";YWJj", "c;", "c;!"] {
        program.print(format!("\x1b]52;{refused}\x07").as_bytes());
        assert_eq!(program.copied(), [""; 0], "{refused}");
    }
    let over_the_limit = format!("\x1b]52;c;{}\x07", "YWFh".repeat(2_500_001));
    program.print(over_the_limit.as_bytes());
    assert!(program.copied().is_empty());
    Ok(())
}

#[test]
fn gt52_an_osc_5522_write_is_done_only_once_it_is_copied() -> TestResult {
    let kept = program(true)?;
    let answer = kept.print(WRITE_ABC);
    assert_eq!(kept.copied(), ["abc"]);
    assert!(answer.contains("status=DONE"), "{answer:?}");

    let lost = program(false)?;
    let answer = lost.print(WRITE_ABC);
    assert_eq!(lost.copied(), ["abc"]);
    assert!(!answer.contains("status=DONE"), "{answer:?}");
    assert!(answer.contains("status=EIO"), "{answer:?}");
    Ok(())
}
