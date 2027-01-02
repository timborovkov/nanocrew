use laravel::db::Transaction;

/// Which languages the server can write down, next to the ones that come with Nanocrew. Their files are in the
/// storage, and this says which to get again when they aren't.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("speech_packs", |table| {
            table.id();
            table.string("name").unique();
            table.timestamps();
        })
        .await
}
