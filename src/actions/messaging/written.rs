use super::answers::Answer;
use super::{approval_address, connect_address, file_address, page_address};
use crate::actions::pages::in_one_line;
use crate::actions::questions::in_words;
use crate::models::{Nano, Run, SharedFile, User};
use crate::services::hidden::reveal;

/// Tell someone their nano waits for an answer that can only be given in the app.
pub async fn ask_in_app(run: &Run, nano: &Nano) -> laravel::Result<String> {
    let is_private = User::find_or_fail(run.user_id).await?.private_notifications;
    let name = if is_private {
        "A nano".to_owned()
    } else {
        escaped(&nano.name)
    };

    Ok(format!(
        "{name} needs your answer before it can go on. You can only give it in the app:\n\n{}",
        link(&approval_address(run))
    ))
}

/// An answer in Markdown, with a link to whatever can't be shown outside the app.
pub fn answer(answer: &Answer, nano: &Nano, chat: &str, max_chars: usize) -> String {
    let mut parts: Vec<String> = answer.said.iter().map(|said| said.content.trim().to_owned()).collect();
    let said = parts.join("\n\n");

    if let Some((end, _)) = said.char_indices().nth(max_chars) {
        // It may end within code, where a link would be part of that...
        let short = said[..end].rsplit_once('\n').map_or(&said[..end], |(start, _)| start);
        let is_open = short
            .lines()
            .filter(|line| line.trim_start().starts_with("```"))
            .count()
            % 2
            == 1;
        let close = if is_open { "\n```" } else { "" };

        parts = vec![
            format!("{short}{close}"),
            format!("The rest is in the app:\n{}", link(chat)),
        ];
    }

    parts.extend(answer.made.files.iter().map(|given| file(given, nano)));
    parts.extend(answer.made.pages.iter().map(|page| {
        format!(
            "Page “{}”:\n{}",
            escaped(&in_one_line(&page.title)),
            link(&page_address(page))
        )
    }));
    parts.extend(
        answer
            .made
            .apps
            .iter()
            .map(|app| format!("Connect {}:\n{}", app.name(), link(&connect_address(*app)))),
    );
    parts.extend(
        answer
            .made
            .pulls
            .iter()
            .map(|pull| format!("{}:\n{}", escaped(&pull.name()), link(&pull.address))),
    );
    parts.extend(
        answer
            .made
            .questions
            .iter()
            .map(|question| escaped(&in_words(question))),
    );
    parts.extend(answer.error.as_deref().map(escaped));

    parts.retain(|part| !part.is_empty());
    parts.join("\n\n")
}

/// Where to find a file, for whoever can't get it itself.
pub fn file(file: &SharedFile, nano: &Nano) -> String {
    format!(
        "File “{}”:\n{}",
        escaped(&in_one_line(&file.name)),
        link(&file_address(nano.id, file))
    )
}

/// An address that can be pressed anywhere.
pub fn link(address: &str) -> String {
    format!("<{address}>")
}

/// Text that Markdown shows as it is.
pub fn escaped(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());

    for char in reveal(text).chars() {
        if "\\`*_[]<".contains(char) {
            plain.push('\\');
        }

        plain.push(char);
    }

    plain
}
