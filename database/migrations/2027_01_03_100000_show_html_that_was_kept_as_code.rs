use laravel::db::{self, Transaction, col, values};

/// There was no other kind for HTML, so whoever asked for some only got to see its code.
pub async fn migrate(_tx: &mut Transaction<'_>) -> laravel::Result<()> {
    db::table("pages")
        .filter(col("kind").eq("code"))
        .filter(col("language").eq("html"))
        .update(values! { kind: "html", language: None::<String> })
        .await?;

    Ok(())
}
