//! Finds what somebody meant who mistyped a name.

/// The end of a message: a question, or nothing if no name is close.
pub(crate) fn suggestion<'name>(
    typed: &str,
    names: impl IntoIterator<Item = &'name str>,
) -> String {
    let typed = typed.to_lowercase().replace('-', "_");
    let nearest = names
        .into_iter()
        .map(|name| (distance(&typed, name), name))
        .min();
    match nearest {
        Some((changes, name)) if changes <= 1 + name.len() / 4 => {
            format!(". Did you mean `{name}`?")
        }
        _ => String::new(),
    }
}

/// How many letters have to be changed, added or left out.
fn distance(one: &str, two: &str) -> usize {
    let two: Vec<char> = two.chars().collect();
    let mut row: Vec<usize> = (0..=two.len()).collect();
    for (y, letter) in one.chars().enumerate() {
        let mut diagonal = row[0];
        row[0] = y + 1;
        for (x, other) in two.iter().enumerate() {
            let changed = diagonal + usize::from(letter != *other);
            diagonal = row[x + 1];
            row[x + 1] = changed.min(diagonal + 1).min(row[x] + 1);
        }
    }
    row[two.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_close_names_are_suggested() {
        let names = ["strength", "frames", "radius"];
        assert_eq!(
            suggestion("strenth", names),
            ". Did you mean `strength`?",
            "a letter is missing"
        );
        assert_eq!(suggestion("colour", names), "", "nothing is close");
        assert_eq!(distance("", "abc"), 3, "all added");
        assert_eq!(distance("abc", "abd"), 1, "one changed");
    }
}
