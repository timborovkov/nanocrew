use laravel::db::{self, Transaction};
use laravel::time::Timestamp;
use serde_json::{Value, json};

#[derive(db::FromRow)]
struct Row {
    id: u64,
    schedule: String,
    next_run_at: Option<Timestamp>,
}

/// Until now a routine had one schedule, and `next_run_at` was when that was due.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("routines", |table| {
            table.json("timers").default("[]");
        })
        .await?;

    let rows: Vec<Row> = tx
        .query("SELECT id, schedule, next_run_at FROM routines")
        .select_as()
        .await?;

    for Row {
        id,
        schedule,
        next_run_at,
    } in rows
    {
        let schedule: Value = serde_json::from_str(&schedule)?;

        if schedule["kind"] != "manual" {
            let timers = json!([{ "schedule": schedule, "next": next_run_at }]).to_string();

            db::query!(tx, "UPDATE routines SET timers = {timers} WHERE id = {id}")
                .update()
                .await?;
        }
    }

    tx.schema()
        .alter("routines", |table| {
            table.drop_column("schedule");
        })
        .await
}
