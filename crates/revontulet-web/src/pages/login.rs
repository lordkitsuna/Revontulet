//! The page that asks for the password.

use maud::DOCTYPE;
use maud::Markup;
use maud::html;

pub(crate) fn login(is_wrong: bool) -> Markup {
    html! {
        (DOCTYPE)
        html lang="en" {
            head {
                meta charset="utf-8";
                meta name="viewport" content="width=device-width, initial-scale=1";
                title { "Revontulet" }
                link rel="icon" href="/icon.svg";
                link rel="stylesheet" href="/style.css";
            }
            body.login {
                form method="post" action="/login" {
                    h1 { img src="/icon.svg" alt=""; "Revontulet" }
                    @if is_wrong { p.refusal role="alert" { "That is not the password." } }
                    label {
                        span { "Password" }
                        input type="password" name="password" autocomplete="current-password"
                            required autofocus;
                    }
                    button.main { "Log in" }
                }
            }
        }
    }
}
