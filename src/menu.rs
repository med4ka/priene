//! Translate a single terminal selection into the existing read-only commands.

use std::ffi::OsString;
use std::io::{self, BufRead, Read, Write};

use priene::Agent;

fn choose(prompt: &str, count: usize, excluded: Option<usize>) -> io::Result<Option<usize>> {
    let mut input = io::stdin().lock();
    let mut output = io::stderr().lock();
    loop {
        write!(output, "{prompt} (q to quit) > ")?;
        output.flush()?;
        let mut line = String::new();
        if input.by_ref().take(64).read_line(&mut line)? == 0 {
            return Ok(None);
        }
        if line.len() == 64 && !line.ends_with('\n') {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Input too long",
            ));
        }
        let answer = line.trim();
        if answer.eq_ignore_ascii_case("q") {
            return Ok(None);
        }
        if let Ok(n) = answer.parse::<usize>() {
            if (1..=count).contains(&n) && Some(n) != excluded {
                return Ok(Some(n));
            }
        }
        if excluded.is_some() {
            writeln!(output, "Choose a different destination number.")?;
        } else {
            writeln!(output, "Choose a listed number.")?;
        }
    }
}

pub(super) fn select() -> io::Result<Option<Vec<OsString>>> {
    writeln!(
        io::stderr(),
        "Priene   |   Local skill tools\n\n  1  Quick check\n  2  List skills across all agents\n  3  Preview a migration\n  4  Try a sample project\n"
    )?;
    let args = match choose("Choose an action", 4, None)? {
        Some(1) => vec!["quick"],
        Some(2) => vec!["list", "--all"],
        Some(3) => {
            let agents = Agent::ALL;
            for (i, agent) in agents.iter().enumerate() {
                writeln!(io::stderr(), "  {}  {}", i + 1, agent.label())?;
            }
            let Some(from) = choose("Source", agents.len(), None)? else {
                return Ok(None);
            };
            let Some(to) = choose("Destination", agents.len(), Some(from))? else {
                return Ok(None);
            };
            return Ok(Some(vec![
                "migrate".into(),
                "--preview".into(),
                "--from".into(),
                agents[from - 1].label().into(),
                "--to".into(),
                agents[to - 1].label().into(),
            ]));
        }
        Some(4) => vec!["demo"],
        _ => return Ok(None),
    };
    Ok(Some(args.into_iter().map(OsString::from).collect()))
}
