use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("pages", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.foreign_id("nano_id").constrained().cascade_on_delete();
            table.string("title");
            table.boolean("titled_after_outside").default(false);
            table.boolean("pinned").default(false);
            table.integer("revision");
            table.string("share_key").nullable().unique();
            table.integer("shared_revision").nullable();
            table.string("shared_title").nullable();
            table.json("preview");
            table.timestamp("saved_at");
            table.timestamps();
            table.index(["nano_id", "saved_at"]);
            table.index(["user_id"]);
        })
        .await?;

    tx.schema()
        .create("page_revisions", |table| {
            table.id();
            table.foreign_id("page_id").constrained().cascade_on_delete();
            table.integer("number");
            table.json("blocks");
            table.json("pictures");
            table.boolean("outside").default(false);
            table.integer("restored_from").nullable();
            table.timestamps();
            table.unique(["page_id", "number"]);
        })
        .await?;

    tx.schema()
        .create("page_pictures", |table| {
            table.id();
            table.foreign_id("page_id").constrained().cascade_on_delete();
            table.string("key").unique();
            table.string("digest");
            table.string("media_type");
            table.integer("width");
            table.integer("height");
            table.binary("image");
            table.timestamps();
        })
        .await
}
