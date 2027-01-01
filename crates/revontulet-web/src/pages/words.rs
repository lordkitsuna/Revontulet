//! `words`: a text of the help, in which names stand between backticks.

use maud::Markup;
use maud::html;

pub(crate) fn words(text: &str) -> Markup {
    html! {
        @for (place, part) in text.split('`').enumerate() {
            @if place % 2 == 1 { code { (part) } } @else { (part) }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_code() {
        assert_eq!(
            words("give `a<b` and").into_string(),
            "give <code>a&lt;b</code> and",
            "marked and harmless"
        );
    }
}
