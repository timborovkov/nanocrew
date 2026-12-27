use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("payment_cards", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.string("name");
            table.string("brand");
            table.string("last_four").length(4);
            table.text("encrypted_details");
            table.boolean("all_nanos");
            table.timestamps();
        })
        .await?;

    tx.schema()
        .create("nano_payment_card", |table| {
            table.foreign_id("nano_id").constrained().cascade_on_delete();
            table.foreign_id("payment_card_id").constrained().cascade_on_delete();
            table.unique(["payment_card_id", "nano_id"]);
        })
        .await?;

    tx.schema()
        .create("payments", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.foreign_id("nano_id").nullable().constrained().null_on_delete();
            table.foreign_id("payment_card_id").nullable().constrained().null_on_delete();
            table.string("chain");
            table.string("site").length(2048);
            table.string("landed_at").length(2048).nullable();
            table.string("card");
            table.string("amount");
            table.string("purchase");
            table.string("status");
            table.timestamps();
            table.index(["nano_id", "created_at"]);
            table.index(["user_id", "site"]);
        })
        .await
}
