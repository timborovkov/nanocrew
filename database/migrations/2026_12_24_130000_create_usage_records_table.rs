use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("usage_records", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            // Not foreign keys, because what was spent stays spent after a nano or key is gone...
            table.big_integer("nano_id").unsigned();
            table.string("nano_name");
            table.big_integer("connection_id").unsigned().nullable();
            table.string("provider").nullable();
            table.string("model");
            table.string("asked_model");
            table.string("purpose");
            table.big_integer("input_tokens").unsigned();
            table.big_integer("cached_tokens").unsigned();
            table.big_integer("cache_write_tokens").unsigned();
            table.big_integer("output_tokens").unsigned();
            table.double("cost").nullable();
            table.timestamp("price_after").nullable();
            table.timestamps();
            table.index(["user_id", "created_at"]);
            table.index(["nano_id", "created_at"]);
            table.index(["connection_id", "created_at"]);
            table.index(["price_after"]);
        })
        .await
}
