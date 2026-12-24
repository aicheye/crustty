//! Saving a run to a file and opening it later.
//!
//! A run is decided by the source and the input, so the file holds those and
//! the current step. Opening it executes the program again.
//!
//! ```text
//! crustty-run 1
//! name list.c
//! step 12
//! source 48        <- length in bytes, then the text
//! ...
//! input 3
//! 6 7
//! ```

use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

const HEADER: &str = "crustty-run";
const VERSION: &str = "1";

/// Extension of the files written by [`SavedRun::save`].
pub const EXTENSION: &str = "crustty";

/// A program, its input, and a position in its history.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedRun {
    /// File name of the program, for display and for saving again
    pub name: String,
    pub source: String,
    pub input: String,
    pub step: usize,
}

impl SavedRun {
    /// True if `text` is a saved run rather than C source.
    pub fn is_saved_run(text: &str) -> bool {
        text.split_whitespace().next() == Some(HEADER)
    }

    /// Where the run of a program is saved: `dir/list.c` -> `dir/list.crustty`.
    pub fn path_for(program: &Path) -> PathBuf {
        program.with_extension(EXTENSION)
    }

    /// Write the run to `path`, replacing only an earlier saved run.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        match fs::read(path) {
            Ok(old) if !old.starts_with(HEADER.as_bytes()) => {
                return Err(io::Error::new(
                    ErrorKind::AlreadyExists,
                    "the file exists and is not a saved run",
                ));
            }
            Err(e) if e.kind() != ErrorKind::NotFound => return Err(e),
            _ => {}
        }
        fs::write(path, self.to_text())
    }

    pub fn to_text(&self) -> String {
        format!(
            "{HEADER} {VERSION}\nname {}\nstep {}\nsource {}\n{}\ninput {}\n{}\n",
            self.name.replace('\n', " "),
            self.step,
            self.source.len(),
            self.source,
            self.input.len(),
            self.input
        )
    }

    /// Read the text of a saved run. The error says what is wrong with it.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut rest = text;
        let version = take_field(&mut rest, HEADER)?;
        if version != VERSION {
            return Err(format!(
                "it was saved by another version of crustty (format {version})"
            ));
        }
        Ok(SavedRun {
            name: take_field(&mut rest, "name")?.to_string(),
            step: take_number(&mut rest, "step")?,
            source: take_text(&mut rest, "source")?,
            input: take_text(&mut rest, "input")?,
        })
    }
}

/// Remove the line `key value` from the start of `rest` and return the value.
fn take_field<'a>(rest: &mut &'a str, key: &str) -> Result<&'a str, String> {
    let (line, after) = rest.split_once('\n').unwrap_or((rest, ""));
    let value = line
        .strip_prefix(key)
        .and_then(|value| value.strip_prefix(' '))
        .ok_or_else(|| format!("'{key}' is missing"))?;
    *rest = after;
    Ok(value)
}

fn take_number(rest: &mut &str, key: &str) -> Result<usize, String> {
    take_field(rest, key)?
        .parse()
        .map_err(|_| format!("'{key}' is not a number"))
}

/// Remove a length line and the text after it.
fn take_text(rest: &mut &str, key: &str) -> Result<String, String> {
    let len = take_number(rest, key)?;
    let text = rest.get(..len).ok_or(format!("'{key}' is cut off"))?;
    *rest = rest[len..].strip_prefix('\n').unwrap_or(&rest[len..]);
    Ok(text.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run() -> SavedRun {
        SavedRun {
            name: "list.c".to_string(),
            source: "int main() {\n  // é\n}\ninput 5\n".to_string(),
            input: "6 7".to_string(),
            step: 12,
        }
    }

    #[test]
    fn round_trip() {
        let text = run().to_text();
        assert!(SavedRun::is_saved_run(&text));
        assert_eq!(SavedRun::parse(&text).unwrap(), run());
        assert!(!SavedRun::is_saved_run(&run().source));
    }

    #[test]
    fn damaged_files_are_errors() {
        let text = run().to_text();
        for bad in [
            text.replace("run 1", "run 2"),
            text.replace("step 12", "step x"),
            text.replace("name list.c\n", ""),
            text.replace("source 31", "source 999"),
            text.replace("source 31", "source 19"),
        ] {
            assert_ne!(bad, text);
            assert!(SavedRun::parse(&bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn save_does_not_replace_other_files() {
        let name = format!("crustty-test-{}.txt", std::process::id());
        let path = std::env::temp_dir().join(name);
        fs::write(&path, "my notes").unwrap();
        assert!(run().save(&path).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "my notes");

        fs::write(&path, run().to_text()).unwrap();
        let later = SavedRun { step: 13, ..run() };
        later.save(&path).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        fs::remove_file(&path).unwrap();
        assert_eq!(SavedRun::parse(&text).unwrap(), later);
    }
}
