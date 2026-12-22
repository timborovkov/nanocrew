use laravel::db::{self, Transaction, values};

/// The colours nanos had when their id picked one, in that order.
const COLORS: [&str; 6] = ["orange", "teal", "blue", "amber", "pink", "green"];

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("nanos", |table| {
            table.string("role").default("");
            table.string("color").default("orange");
            table.integer("glyph").default(1);
            table.timestamp("archived_at").nullable();
        })
        .await?;

    // Everyone keeps the face they already had...
    let ids: Vec<u64> = db::table("nanos").pluck("id").await?;

    for id in ids {
        db::table("nanos")
            .filter(db::col("id").eq(id))
            .update(values! { color: COLORS[(id % 6) as usize], glyph: id })
            .await?;
    }

    Ok(())
}
