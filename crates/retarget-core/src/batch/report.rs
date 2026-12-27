//! The result of a batch as plain text.

use super::Outcome;
use serde::{Deserialize, Serialize};
use std::fmt::Write;

/// One file of a report.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entry {
    pub name: String,
    pub outcome: Outcome,
}

type Section = (&'static str, fn(&Outcome) -> bool);

pub fn report(entries: &[Entry]) -> String {
    let count = |test: fn(&Outcome) -> bool| entries.iter().filter(|e| test(&e.outcome)).count();
    let warned = count(Outcome::has_warnings);
    let mut text = format!(
        "FBX Retarget report\n{} files: {} converted ({warned} with warnings), {} failed, {} skipped, {} cancelled\n",
        entries.len(),
        count(|o| matches!(o, Outcome::Converted { .. })),
        count(|o| matches!(o, Outcome::Failed { .. })),
        count(|o| matches!(o, Outcome::Skipped)),
        count(|o| matches!(o, Outcome::Cancelled)),
    );
    if warned > 0 {
        text.push_str("Files with warnings are converted and their output is written.\n");
    }
    let sections: [Section; 5] = [
        ("Failed, no output", |o| matches!(o, Outcome::Failed { .. })),
        (
            "Converted with warnings, output written",
            Outcome::has_warnings,
        ),
        ("Converted", |o| {
            matches!(o, Outcome::Converted { .. }) && !o.has_warnings()
        }),
        ("Skipped, the output file already exists", |o| {
            matches!(o, Outcome::Skipped)
        }),
        ("Cancelled, not converted", |o| {
            matches!(o, Outcome::Cancelled)
        }),
    ];
    for (title, belongs) in sections {
        let mut entries = entries.iter().filter(|e| belongs(&e.outcome)).peekable();
        if entries.peek().is_some() {
            let _ = writeln!(text, "\n{title}:"); // writing to a String cannot fail
        }
        for entry in entries {
            describe(&mut text, entry);
        }
    }
    text
}

fn describe(text: &mut String, entry: &Entry) {
    let _ = match &entry.outcome {
        Outcome::Failed { reason } => writeln!(text, "  {}: {reason}", entry.name),
        Outcome::Skipped | Outcome::Cancelled => writeln!(text, "  {}", entry.name),
        Outcome::Converted {
            output,
            take,
            foot,
            warnings,
        } => {
            let _ = writeln!(text, "  {} -> {}", entry.name, output.display());
            let _ = write!(text, "    take \"{take}\"");
            if let Some(foot) = foot {
                let _ = write!(text, ", feet below floor: {:.1} cm", foot.cm);
                if foot.cm > 0.0 {
                    let _ = write!(text, " (frame {})", foot.frame);
                }
            }
            text.push('\n');
            for warning in warnings {
                let _ = writeln!(text, "    warning: {warning}");
            }
            Ok(())
        }
    };
}
