//! `Workflow`: the steps of a file, and the file of steps.

use std::fmt;
use std::fs::File;
use std::io;
use std::io::Read;
use std::path::Path;
use std::str::FromStr;

use crate::problem::Problem;

/// The longest file that is read, in bytes.
const MOST_BYTES: usize = 1024 * 1024;

/// What a workflow file says. Its text comes from `to_string`. No name, value or comment
/// may have a line break, as files have no way to write that.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Workflow {
    /// From the first to the last.
    pub steps: Vec<Step>,
    /// The comments and empty lines after the last step.
    pub ending: Vec<String>,
}

/// One line of a workflow file.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Step {
    /// Where it is in the file, counted from 1.
    pub line: usize,
    /// What to do, such as `resize`.
    pub name: String,
    /// What comes after it.
    pub arguments: Vec<Argument>,
    /// The comments and empty lines above it, as they are in the file.
    pub comments: Vec<String>,
    /// The comment at the end of the line, from its `#` on.
    pub remark: Option<String>,
}

/// A setting of a step: `strength=2`, or `2` alone.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Argument {
    /// Which setting it is. Without a name its place counts.
    pub name: Option<String>,
    /// What it is set to.
    pub value: String,
}

impl Step {
    /// A step for a new workflow. `line` is where it is in the file, counted from 1.
    #[must_use]
    pub fn new(line: usize, name: &str, arguments: Vec<Argument>) -> Self {
        Self {
            line,
            name: name.to_owned(),
            arguments,
            comments: Vec::new(),
            remark: None,
        }
    }
}

impl Argument {
    /// A setting with its name, or `None` if its place says which it is.
    #[must_use]
    pub fn new(name: Option<&str>, value: &str) -> Self {
        Self {
            name: name.map(str::to_owned),
            value: value.to_owned(),
        }
    }
}

impl FromStr for Workflow {
    type Err = Problem;

    fn from_str(text: &str) -> Result<Self, Problem> {
        if text.len() > MOST_BYTES {
            return Err(Problem::new(1, "the file is larger than 1 MiB"));
        }
        let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
        let mut steps = Vec::new();
        let mut comments = Vec::new();
        for (place, content) in text.lines().enumerate() {
            let line = place + 1;
            let (mut words, remark) = words(content).map_err(|text| Problem::new(line, text))?;
            if words.is_empty() {
                comments.push(content.trim().to_owned());
                continue;
            }
            let first = words.remove(0);
            if first.name.is_some() {
                let text = "a line starts with what to do, such as `resize`";
                return Err(Problem::new(line, text));
            }
            steps.push(Step {
                line,
                name: first.value,
                arguments: words,
                comments: std::mem::take(&mut comments),
                remark,
            });
        }
        Ok(Self {
            steps,
            ending: comments,
        })
    }
}

/// Reads a workflow file, but not more of it than one can be.
///
/// # Errors
/// If it cannot be read, or is not a text, or is too long.
pub fn read_file(path: &Path) -> io::Result<String> {
    let most = u64::try_from(MOST_BYTES).unwrap_or(u64::MAX);
    let mut text = Vec::new();
    File::open(path)?.take(most + 1).read_to_end(&mut text)?;
    if text.len() > MOST_BYTES {
        return Err(io::Error::other("it is too large for a workflow file"));
    }
    String::from_utf8(text).map_err(|_| io::Error::other("it is not a text"))
}

/// Takes a line apart at its spaces, but not inside of quotes. Gives the comment at its end too,
/// which starts with `#`.
fn words(line: &str) -> Result<(Vec<Argument>, Option<String>), String> {
    let mut words = Vec::new();
    let mut letters = line.chars().peekable();
    loop {
        while letters.next_if(|letter| letter.is_whitespace()).is_some() {}
        if matches!(letters.peek(), None | Some('#')) {
            let remark: String = letters.collect();
            let remark = remark.trim_end().to_owned();
            return Ok((words, Some(remark).filter(|remark| !remark.is_empty())));
        }
        let mut name = None;
        let mut value = String::new();
        let mut was_quoted = false;
        while let Some(letter) = letters.next_if(|letter| !letter.is_whitespace()) {
            match letter {
                '"' => {
                    was_quoted = true;
                    loop {
                        match letters.next() {
                            Some('"') if letters.next_if_eq(&'"').is_some() => value.push('"'),
                            Some('"') => break,
                            Some(letter) => value.push(letter),
                            None => return Err("a quote has no end".to_owned()),
                        }
                    }
                }
                '=' if name.is_none() && !was_quoted && is_name(&value) => {
                    name = Some(std::mem::take(&mut value));
                }
                letter => value.push(letter),
            }
        }
        let is_torn = value.is_empty() || (name.is_none() && value.starts_with('='));
        if is_torn && !was_quoted {
            return Err("there can be no space around `=`, as in `strength=2`".to_owned());
        }
        words.push(Argument { name, value });
    }
}

fn is_name(text: &str) -> bool {
    let mut letters = text.chars();
    letters
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic())
        && letters.all(|letter| letter.is_ascii_alphanumeric() || letter == '_')
}

impl fmt::Display for Workflow {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        for step in &self.steps {
            for comment in &step.comments {
                writeln!(formatter, "{comment}")?;
            }
            formatter.write_str(&step.name)?;
            for argument in &step.arguments {
                formatter.write_str(" ")?;
                if let Some(name) = &argument.name {
                    write!(formatter, "{name}=")?;
                }
                formatter.write_str(&quoted(&argument.value))?;
            }
            if let Some(remark) = &step.remark {
                write!(formatter, " {remark}")?;
            }
            formatter.write_str("\n")?;
        }
        for comment in &self.ending {
            writeln!(formatter, "{comment}")?;
        }
        Ok(())
    }
}

/// With quotes where it would be read as something else without them.
fn quoted(value: &str) -> String {
    let is_plain = !value.is_empty()
        && !value.contains(|letter: char| letter.is_whitespace() || "\"#=".contains(letter));
    if is_plain {
        value.to_owned()
    } else {
        format!("\"{}\"", value.replace('"', "\"\""))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_become_steps_and_steps_become_lines() {
        let text = "# A film\nopen \"my film.mkv\"\n\n  resize 1280 height=720 # smaller\n\
                    save a#b.mkv note=\"\" other=\"say \"\"hi\"\"\"\n# The end\n";
        let workflow: Workflow = text.parse().expect("it is right");
        let lines: Vec<usize> = workflow.steps.iter().map(|step| step.line).collect();
        assert_eq!(lines, [2, 4, 5], "where the steps are");
        assert_eq!(
            workflow.to_string(),
            "# A film\nopen \"my film.mkv\"\n\nresize 1280 height=720 # smaller\n\
             save \"a#b.mkv\" note=\"\" other=\"say \"\"hi\"\"\"\n# The end\n",
            "the same steps as text"
        );
        let again: Workflow = workflow.to_string().parse().expect("it is right");
        let pairs = workflow.steps.iter().zip(&again.steps);
        for (one, two) in pairs {
            assert_eq!(one.arguments, two.arguments, "{}", one.name);
        }
    }

    #[test]
    fn names_end_at_the_first_equals_sign() {
        let workflow: Workflow = "open a=b=c \"d=e\" ./f=g".parse().expect("it is right");
        let arguments = &workflow.steps[0].arguments;
        let found: Vec<_> = arguments
            .iter()
            .map(|argument| (argument.name.as_deref(), argument.value.as_str()))
            .collect();
        assert_eq!(
            found,
            [(Some("a"), "b=c"), (None, "d=e"), (None, "./f=g")],
            "names and values"
        );
    }

    #[test]
    fn what_cannot_be_read_names_its_line() {
        for (text, line) in [
            ("open a\nopen \"b", 2),
            ("\n\na=b", 3),
            ("x a = 2", 1),
            ("x a =2", 1),
        ] {
            let problem = text.parse::<Workflow>().expect_err("it is wrong");
            assert_eq!(problem.line, line, "{problem}");
        }
    }
}
