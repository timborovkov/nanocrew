use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    // Until now, all of it was Claude Code...
    for table in ["coding_workplaces", "coding_sessions"] {
        tx.schema()
            .alter(table, |table| {
                table.string("agent").default("claude");
            })
            .await?;
    }

    tx.schema()
        .alter("coding_computers", |table| {
            // Which agents were signed in when we last asked them...
            table.json("agents").default("[]");
        })
        .await?;
    tx.query(r#"UPDATE coding_computers SET agents = '["claude"]' WHERE signed_in"#)
        .update()
        .await?;

    tx.schema()
        .alter("coding_computers", |table| {
            table.drop_column("signed_in");
        })
        .await
}
