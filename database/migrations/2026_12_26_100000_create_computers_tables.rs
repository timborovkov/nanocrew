use laravel::db::{self, Transaction};

use crate::config::services::RailwayConfig;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("computers", |table| {
            table.id();
            table.string("sandbox");
            table.string("place").index();
            table.timestamps();
            table.unique(["sandbox", "place"]);
        })
        .await?;

    tx.schema()
        .create("computer_places", |table| {
            table.id();
            table.string("place").unique();
            table.boolean("chosen").default(false);
            table.text("encrypted_key").nullable();
            table.string("key_hint").nullable();
            table.string("account").nullable();
            table.timestamps();
        })
        .await?;

    // Until now, only the server's configuration decided where computers were...
    let on_railway = laravel::config()
        .section::<RailwayConfig>()
        .token
        .as_ref()
        .is_some_and(|token| !token.is_empty());
    let place = if on_railway { "railway" } else { "local" };
    let now = laravel::now();

    db::query!(
        "INSERT INTO computers (sandbox, place, created_at, updated_at)
        SELECT sandbox, {place}, {now}, {now} FROM nanos
        UNION SELECT sandbox, {place}, {now}, {now} FROM leftover_computers"
    )
    .statement()
    .await?;

    tx.schema().drop("leftover_computers").await
}
