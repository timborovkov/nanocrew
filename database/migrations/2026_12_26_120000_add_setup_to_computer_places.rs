use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("computer_places", |table| {
            table.string("setup").nullable();
            table.text("setup_problem").nullable();
            table.big_integer("set_up_by").nullable();
        })
        .await
}
