use laravel::db::{self, Transaction, values};

/// The six colours there were, by the names they had.
const COLORS: [(&str, &str); 6] = [
    ("orange", "#e0643c"),
    ("teal", "#3aa58c"),
    ("blue", "#6d86e0"),
    ("amber", "#c98a1b"),
    ("pink", "#c0609f"),
    ("green", "#74a83f"),
];

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("nanos", |table| {
            table.string("picture").nullable();
        })
        .await?;

    for (name, color) in COLORS {
        db::table("nanos")
            .filter(db::col("color").eq(name))
            .update(values! { color: color })
            .await?;
    }

    tx.schema()
        .create("nano_pictures", |table| {
            table.id();
            table.foreign_id("nano_id").unique().constrained().cascade_on_delete();
            table.string("key").unique();
            table.string("media_type");
            table.binary("image");
            table.timestamps();
        })
        .await
}
