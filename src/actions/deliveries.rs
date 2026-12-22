use std::collections::HashMap;

use laravel::ai::{Attachment, AttachmentSource, ContentPart, Message};
use laravel::db::{self, values};
use serde_json::json;

use crate::actions::uploads;
use crate::models::{Nano, Run, Trigger, Upload};
use crate::services::sandbox::Sandbox;

const MESSAGES: &str = "agent_conversation_messages";

/// Providers take images of up to 5 MB, counted after an encoding that adds a third.
const MAX_IMAGE_BYTES: u64 = 3_500_000;

/// How much of the conversation's older images goes along with each request. Providers limit both
/// the number of images and the size of the whole request.
const MAX_OLDER_IMAGES: usize = 16;
const MAX_OLDER_IMAGE_BYTES: u64 = 9_000_000;

/// A message on its way to the model, with its files already on the nano's computer.
pub struct Delivery {
    run_id: u64,
    said: String,
    /// Tells the model where the files are. The owner never sees it.
    note: Option<String>,
    images: Vec<Image>,
}

struct Image {
    reference: Attachment,
    inline: Attachment,
}

impl Delivery {
    pub async fn prepare(nano: &Nano, run: &Run) -> laravel::Result<Self> {
        let files = uploads::of_runs(vec![run.id]).await?;
        let mut lines = Vec::new();
        let mut images = Vec::new();

        for file in &files {
            let bytes = uploads::read(file).await?;
            let sandbox = laravel::resolve::<Sandbox>().await?;
            let path = file.workspace_path();

            // A message is still worth answering when its file can't be put in the workspace...
            lines.push(match sandbox.write_file(&nano.sandbox, &path, &bytes).await {
                Ok(()) => format!("- /workspace/{path} ({}, {} bytes)", file.media_type, file.size),
                Err(error) => {
                    laravel::report(error);
                    format!("- {} (couldn't be put on your computer)", file.name)
                }
            });

            if file.is_image() && file.size <= MAX_IMAGE_BYTES {
                images.push(Image {
                    reference: uploads::reference(file),
                    inline: Attachment::from_bytes(&bytes, &file.media_type).name(&file.name),
                });
            }
        }

        Ok(Self {
            run_id: run.id,
            said: run.prompt.clone(),
            note: (!lines.is_empty()).then(|| format!("Files sent with this message:\n{}", lines.join("\n"))),
            images,
        })
    }

    pub fn has_files(&self) -> bool {
        self.note.is_some()
    }

    /// What the model reads.
    pub fn text(&self) -> String {
        match &self.note {
            Some(note) => format!("{}\n\n{note}", self.said).trim_start().to_owned(),
            None => self.said.clone(),
        }
    }

    pub fn attachments(&self) -> impl Iterator<Item = Attachment> {
        self.images.iter().map(|image| image.inline.clone())
    }

    /// The message to send now, images and all.
    pub fn message(&self) -> Message {
        Message::user_with_attachments(self.text(), self.attachments().collect())
    }

    /// The message to save. It points to its images, and the framework reads them when it loads
    /// the conversation.
    fn saved(&self) -> laravel::Result<String> {
        let images = self.images.iter().map(|image| image.reference.clone()).collect();

        Ok(serde_json::to_string(&Message::user_with_attachments(
            self.text(),
            images,
        ))?)
    }

    /// Add the message to the conversation.
    pub async fn save(&self, nano: &Nano) -> laravel::Result<u64> {
        let id = db::table(MESSAGES)
            .insert_get_id(
                values! {
                    conversation_id: nano.conversation_id.as_str(),
                    agent: "NanoAgent",
                    role: "user",
                    status: "completed",
                    content: self.said.as_str(),
                    payload: self.saved()?,
                    meta: json!({ "trigger": Trigger::Message, "run_id": self.run_id }).to_string(),
                    created_at: laravel::now(),
                },
                "id",
            )
            .await?;

        Ok(u64::try_from(id)?)
    }

    /// Tidy the message after the framework saved it, with the note as if the owner had written
    /// it and a copy of every image.
    pub async fn tidy(&self, conversation_id: &str) -> laravel::Result<()> {
        let (said, payload, run_id) = (self.said.as_str(), self.saved()?, self.run_id);

        db::query!(
            "UPDATE agent_conversation_messages SET content = {said}, payload = {payload}
            WHERE conversation_id = {conversation_id} AND role = 'user' AND json_extract(meta, '$.run_id') = {run_id}"
        )
        .update()
        .await?;

        Ok(())
    }
}

#[derive(db::FromRow)]
struct WithImages {
    id: u64,
    payload: String,
}

/// Stop sending the oldest images to the model, once there are too many to send every time.
pub async fn forget_older_images(nano: &Nano) -> laravel::Result<()> {
    let rows = with_images(nano, 0).await?;

    if rows.is_empty() {
        return Ok(());
    }

    let sizes: HashMap<_, _> = Upload::query()
        .filter(Upload::nano_id.eq(nano.id))
        .get()
        .await?
        .into_iter()
        .map(|upload| (upload.path, upload.size))
        .collect();
    let (mut count, mut bytes) = (0, 0);

    for row in rows {
        let message: Message = serde_json::from_str(&row.payload)?;

        for image in message.attachments() {
            count += 1;
            bytes += match &image.source {
                AttachmentSource::Storage { path, .. } => sizes.get(path).copied(),
                _ => None,
            }
            .unwrap_or(MAX_IMAGE_BYTES);
        }

        if count > MAX_OLDER_IMAGES || bytes > MAX_OLDER_IMAGE_BYTES {
            forget_images(row.id, message).await?;
        }
    }

    Ok(())
}

/// Stop sending images the model has never replied to, because one the provider turns down would
/// make every later request fail too. Returns whether there were any.
pub async fn forget_unanswered_images(nano: &Nano) -> laravel::Result<bool> {
    let rows = with_images(nano, last_reply(nano).await?).await?;
    let any = !rows.is_empty();

    for row in rows {
        let message = serde_json::from_str(&row.payload)?;
        forget_images(row.id, message).await?;
    }

    Ok(any)
}

/// The id of the model's latest message in the conversation, or 0.
pub async fn last_reply(nano: &Nano) -> laravel::Result<u64> {
    let latest = db::table(MESSAGES)
        .filter(db::col("conversation_id").eq(nano.conversation_id.as_str()))
        .filter(db::col("role").eq("assistant"))
        .order_by(db::col("id").desc())
        .value::<u64>("id")
        .await?;

    Ok(latest.unwrap_or(0))
}

/// Messages with images the model still gets, newest first.
async fn with_images(nano: &Nano, after: u64) -> laravel::Result<Vec<WithImages>> {
    let conversation_id = nano.conversation_id.as_str();

    // Quotes in what people write are escaped, so only a real attachment matches...
    db::query!(
        r#"SELECT id, payload FROM agent_conversation_messages
        WHERE conversation_id = {conversation_id} AND id > {after} AND role = 'user'
        AND payload LIKE '%"type":"attachment"%' ORDER BY id DESC"#
    )
    .select_as()
    .await
}

async fn forget_images(id: u64, mut message: Message) -> laravel::Result<()> {
    message
        .content
        .retain(|part| !matches!(part, ContentPart::Attachment(_)));

    db::table(MESSAGES)
        .filter(db::col("id").eq(id))
        .update(values! { payload: serde_json::to_string(&message)? })
        .await?;

    Ok(())
}
