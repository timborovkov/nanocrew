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

/// Each bullet, or paragraph where there are none, becomes an entry of its own.
fn entries(memory: &str) -> Vec<String> {
    let mut blocks: Vec<String> = Vec::new();
    let mut open = false;

    for line in memory.lines() {
        let bullet = line.strip_prefix("- ").or_else(|| line.strip_prefix("* "));

        if line.trim().is_empty() {
            open = false;
        } else if let (None, true, Some(block)) = (bullet, open, blocks.last_mut()) {
            block.push('\n');
            block.push_str(line);
        } else {
            blocks.push(bullet.unwrap_or(line).to_owned());
            open = true;
        }
    }

    blocks
        .iter()
        .flat_map(|block| pieces(block.trim()))
        .filter(|piece| !piece.is_empty())
        .collect()
}

/// Cut a long block at spaces, so every piece is short enough to edit.
fn pieces(mut text: &str) -> Vec<String> {
    let mut pieces = Vec::new();

    while let Some((limit, _)) = text.char_indices().nth(MAX_CHARS) {
        let cut = text[..limit]
            .rfind(char::is_whitespace)
            .filter(|&cut| cut > 0)
            .unwrap_or(limit);

        pieces.push(text[..cut].trim_end().to_owned());
        text = text[cut..].trim_start();
    }

    pieces.push(text.to_owned());
    pieces
}
