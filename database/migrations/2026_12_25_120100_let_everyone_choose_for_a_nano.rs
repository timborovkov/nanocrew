use laravel::db::Transaction;

/// A nano's mode and model were its own, and so its owner's choice. Now everyone who uses a nano
/// chooses for themselves.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("nano_choices", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.foreign_id("nano_id").constrained().cascade_on_delete();
            table.string("approval_mode").nullable();
            table
                .foreign_id("model_connection_id")
                .nullable()
                .constrained()
                .null_on_delete();
            table.string("model_name").nullable();
            table.timestamps();
            table.unique(["user_id", "nano_id"]);
            table.index("nano_id");
        })
        .await?;

    tx.query(
        "INSERT INTO nano_choices
            (user_id, nano_id, approval_mode, model_connection_id, model_name, created_at, updated_at)
        SELECT user_id, id, approval_mode, model_connection_id, model_name, updated_at, updated_at
        FROM nanos WHERE approval_mode IS NOT NULL OR model_connection_id IS NOT NULL",
    )
    .update()
    .await?;

    tx.schema()
        .alter("nanos", |table| {
            table.drop_foreign(["model_connection_id"]);
            table.drop_column(["approval_mode", "model_connection_id", "model_name"]);
        })
        .await
}
