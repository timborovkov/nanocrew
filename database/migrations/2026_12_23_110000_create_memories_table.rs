use laravel::db::{self, Transaction, values};

const MAX_CHARS: usize = 1_000;

#[derive(db::FromRow)]
struct Nano {
    id: u64,
    user_id: u64,
    memory: String,
}

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("memories", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.foreign_id("nano_id").nullable().constrained().cascade_on_delete();
            table
                .foreign_id("author_id")
                .nullable()
                .references("nanos")
                .null_on_delete();
            table.boolean("by_owner").default(false);
            table.text("text");
            table.timestamps();
            table.index(["user_id", "nano_id", "id"]);
        })
        .await?;

    // Until now, everything a nano remembered was one text on its row...
    let nanos: Vec<Nano> = db::table("nanos")
        .select(["id", "user_id", "memory"])
        .order_by("id")
        .get()
        .await?;
    let now = laravel::now();

    for nano in nanos {
        for text in entries(&nano.memory) {
            db::table("memories")
                .insert(values! {
                    user_id: nano.user_id,
                    nano_id: nano.id,
                    author_id: nano.id,
                    by_owner: false,
                    text: text,
                    created_at: &now,
                    updated_at: &now,
                })
                .await?;
        }
    }

    tx.schema()
        .alter("nanos", |table| {
            table.drop_column("memory");
        })
        .await
}

/// Each bullet becomes an entry of its own, and so does each paragraph.
fn entries(memory: &str) -> Vec<String> {
    let mut lines: Vec<&str> = Vec::new();

    for line in memory.lines() {
        // A heading stays with what it's about, even with space between them...
        if line.trim().is_empty() && lines.last().is_some_and(|line| is_heading(line)) {
            continue;
        }

        lines.push(line);
    }

    lines
        .split(|line| line.trim().is_empty())
        .flat_map(|paragraph| {
            if has_heading(paragraph) {
                vec![paragraph.join("\n")]
            } else {
                bullets(paragraph)
            }
        })
        .flat_map(|entry| pieces(entry.trim()))
        .filter(|piece| !piece.is_empty())
        .collect()
}

fn is_heading(line: &str) -> bool {
    line.starts_with('#') || (line.trim_end().ends_with(':') && unbulleted(line).is_none())
}

fn unbulleted(line: &str) -> Option<&str> {
    line.strip_prefix("- ").or_else(|| line.strip_prefix("* "))
}

/// Whether a list has a line above it, like `Allergies:`, that it makes no sense without.
fn has_heading(paragraph: &[&str]) -> bool {
    paragraph.windows(2).any(|pair| {
        // An indented line belongs to the bullet above it...
        let text = unbulleted(pair[0]).is_none() && !pair[0].starts_with(char::is_whitespace);

        text && unbulleted(pair[1].trim_start()).is_some()
    })
}

fn bullets(paragraph: &[&str]) -> Vec<String> {
    let mut entries: Vec<String> = Vec::new();

    for line in paragraph {
        match (unbulleted(line), entries.last_mut()) {
            (None, Some(entry)) => {
                entry.push('\n');
                entry.push_str(line);
            }
            (bullet, _) => entries.push(bullet.unwrap_or(line).to_owned()),
        }
    }

    entries
}

/// Cut a long entry between lines or words, so every piece is short enough to edit.
fn pieces(mut text: &str) -> Vec<String> {
    let mut pieces = Vec::new();

    while let Some((limit, _)) = text.char_indices().nth(MAX_CHARS) {
        let cut = text[..limit]
            .rfind('\n')
            .or_else(|| text[..limit].rfind(char::is_whitespace))
            .filter(|&cut| cut > 0)
            .unwrap_or(limit);

        pieces.push(text[..cut].trim_end().to_owned());
        text = text[cut..].trim_start();
    }

    pieces.push(text.to_owned());
    pieces
}
