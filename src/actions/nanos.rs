use laravel::db::{self, values};
use laravel::model::create;

use crate::actions::uploads;
use crate::models::{Nano, User};
use crate::services::sandbox::Sandbox;

/// The participant type stored conversations are filed under.
pub const PARTICIPANT: &str = "nanos";

pub async fn hire(user: &User, name: &str, job: &str) -> laravel::Result<Nano> {
    let conversation_id = laravel::str::uuid7().to_string();
    let sandbox = format!("nanocrew-{}", laravel::str::uuid7());

    db::transaction(async |_tx| {
        let nano = create!(Nano {
            user: user,
            name: name,
            job: job,
            memory: "",
            auto_approve: false,
            conversation_id: &conversation_id,
            sandbox: &sandbox,
        })
        .await?;

        open_conversation(&nano).await?;

        Ok(nano)
    })
    .await
}

pub async fn open_conversation(nano: &Nano) -> laravel::Result<()> {
    let now = laravel::now();

    db::table("agent_conversations")
        .insert(values! {
            id: nano.conversation_id.as_str(),
            participant_type: PARTICIPANT,
            participant_id: nano.id.to_string(),
            title: nano.name.as_str(),
            created_at: &now,
            updated_at: &now,
        })
        .await?;

    Ok(())
}

pub async fn retire(nano: Nano, sandbox: &Sandbox) -> laravel::Result<()> {
    if let Err(error) = sandbox.destroy(&nano.sandbox).await {
        tracing::warn!(sandbox = nano.sandbox, %error, "couldn't remove a retired nano's container");
    }

    let nano_id = nano.id;

    db::transaction(async |_tx| {
        db::table("agent_conversation_messages")
            .filter(db::col("conversation_id").eq(nano.conversation_id.as_str()))
            .delete()
            .await?;

        db::table("agent_conversations")
            .filter(db::col("id").eq(nano.conversation_id.as_str()))
            .delete()
            .await?;

        nano.delete().await
    })
    .await?;

    // Afterwards, so a file sent meanwhile has no nano to belong to and cleans up after itself...
    uploads::remove_all(nano_id).await
}
