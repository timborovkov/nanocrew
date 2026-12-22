use laravel::db::{self, Transaction, values};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("users", |table| {
            table.string("approval_mode").default("ask");
            table
                .foreign_id("approval_connection_id")
                .nullable()
                .references("model_connections")
                .null_on_delete();
            table.string("approval_model_name").nullable();
        })
        .await?;

    tx.schema()
        .alter("nanos", |table| {
            table.string("approval_mode").nullable();
        })
        .await?;

    // A trusted nano keeps going without questions. Every other one follows its owner's account,
    // which starts on Ask, so nobody is asked less than before...
    db::table("nanos")
        .filter(db::col("auto_approve").eq(true))
        .update(values! { approval_mode: "never" })
        .await?;

    tx.schema()
        .alter("nanos", |table| {
            table.drop_column("auto_approve");
        })
        .await?;

    tx.schema()
        .alter("runs", |table| {
            table.json("review").nullable();
        })
        .await
}
