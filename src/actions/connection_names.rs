//! Keeps the names of one person's connections apart, for them and for their nanos.

use laravel::db;

use crate::actions::connections::servers;
use crate::models::{McpServer, Person};
use crate::services::mcp::schemas;

/// Whether someone already has another connection that reads the same.
pub async fn is_taken(person: Person, name: &str, except: Option<u64>) -> laravel::Result<bool> {
    let wanted = as_read(name);

    Ok(servers(person)
        .await?
        .iter()
        .any(|server| Some(server.id) != except && as_read(&server.name) == wanted))
}

/// The name itself, or with a number if it's taken.
pub async fn free_name(person: Person, name: String) -> laravel::Result<String> {
    let mut free = name.clone();
    let mut number = 2;

    while is_taken(person, &free, None).await? {
        free = format!("{name} {number}");
        number += 1;
    }

    Ok(free)
}

/// What a new server's tools are called after. Never something a removed server had, because its
/// tools are still in old chats, and a nano may call them again.
pub async fn free_slug(person: Person, name: &str) -> laravel::Result<String> {
    let wanted = schemas::slug(name);
    let mut taken: Vec<String> = db::table("retired_slugs")
        .filter(db::col("user_id").eq(person.id()))
        .pluck("slug")
        .await?;
    taken.extend(servers(person).await?.into_iter().map(|server| server.slug));
    let mut slug = wanted.clone();
    let mut number = 2;

    while taken.contains(&slug) {
        slug = format!("{wanted}_{number}");
        number += 1;
    }

    Ok(slug)
}

/// Remember what a server's tools were called after, before it's removed.
pub async fn retire(server: &McpServer) -> laravel::Result<()> {
    db::table("retired_slugs")
        .insert(db::values! { user_id: server.user_id, slug: server.slug.clone() })
        .await?;

    Ok(())
}

/// A name the way it looks: without capitals, and with every kind of space the same.
fn as_read(name: &str) -> String {
    let plain: String = name
        .chars()
        .filter(|c| !is_invisible(*c))
        .map(|c| if is_blank(c) { ' ' } else { c })
        .collect();

    plain.to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Letters that look like a space.
fn is_blank(c: char) -> bool {
    c.is_whitespace() || matches!(c, '\u{115F}' | '\u{1160}' | '\u{2800}' | '\u{3164}' | '\u{FFA0}')
}

/// Characters that take no room at all.
fn is_invisible(c: char) -> bool {
    (c.is_control() && !c.is_whitespace())
        || matches!(
            c,
            '\u{AD}'
                | '\u{34F}'
                | '\u{61C}'
                | '\u{17B4}'..='\u{17B5}'
                | '\u{180B}'..='\u{180F}'
                | '\u{200B}'..='\u{200F}'
                | '\u{202A}'..='\u{202E}'
                | '\u{2060}'..='\u{206F}'
                | '\u{FE00}'..='\u{FE0F}'
                | '\u{FEFF}'
                | '\u{E0000}'..='\u{E0FFF}'
        )
}
