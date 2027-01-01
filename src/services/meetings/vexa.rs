use laravel::http::client;
use laravel::http::client::reqwest::Url;
use serde_json::{Value, json};

use super::link::Link;
use super::{LONGEST, Line, PATIENCE, Said, Seen, Service, Trouble, Visit, id, joined, unreadable};
use crate::models::{Meeting, Platform};

pub const CLOUD: &str = "https://api.cloud.vexa.ai";

pub async fn check(service: &Service) -> Result<String, Trouble> {
    let answer = service.ask(client::get(service.at("/bots/status"))).await?;

    // Any website answers something...
    if answer.is_object() {
        Ok(service.address.clone())
    } else {
        Err(unreadable(service.kind))
    }
}

pub async fn send(service: &Service, link: &Link, name: &str) -> Result<Visit, Trouble> {
    let body = json!({
        "meeting_url": link.url,
        "bot_name": name,
        // What was said is enough, so nobody keeps their voices...
        "recording_enabled": false,
        "transcribe_enabled": true,
        "automatic_leave": {
            "max_wait_for_admission": PATIENCE.as_millis(),
            "no_one_joined_timeout": PATIENCE.as_millis(),
            "max_bot_time": LONGEST.as_millis(),
        },
    });
    let answer = service.ask(client::post(service.at("/bots")).json(body)).await?;

    Ok(Visit {
        id: id(&answer["id"]).ok_or_else(|| unreadable(service.kind))?,
        code: answer["native_meeting_id"].as_str().map(ToOwned::to_owned),
    })
}

pub async fn look(service: &Service, visit: &str) -> Result<Seen, Trouble> {
    let answer = service
        .ask(client::get(service.at(&format!("/meetings/{visit}"))))
        .await?;
    let status = answer["status"].as_str().ok_or_else(|| unreadable(service.kind))?;

    Ok(match status {
        "awaiting_admission" | "needs_help" => Seen::Waiting,
        "active" | "stopping" => Seen::Listening,
        "completed" | "failed" => Seen::Over(problem(&answer, status == "failed")),
        _ => Seen::Joining,
    })
}

/// Why it never got in. After that, anything that ends it only ends what was said.
fn problem(answer: &Value, has_failed: bool) -> Option<&'static str> {
    match answer["completion_reason"].as_str().unwrap_or_default() {
        "awaiting_admission_timeout" => Some("Nobody let it in."),
        "awaiting_admission_rejected" => Some("Someone in the meeting turned it away."),
        "startup_alone" => Some("Nobody else was there."),
        "auth_session_missing" => Some("The meeting only lets in people who are signed in."),
        "meeting_not_found" | "validation_error" => Some("Vexa couldn’t find a meeting at that link."),
        "join_failure" => Some("It couldn’t get into the meeting."),
        _ if has_failed && answer["failure_stage"].as_str() != Some("active") => {
            Some("It couldn’t get into the meeting.")
        }
        _ => None,
    }
}

pub async fn leave(service: &Service, meeting: &Meeting) -> Result<(), Trouble> {
    let platform = match meeting.platform {
        Platform::GoogleMeet => "google_meet",
        Platform::Zoom => "zoom",
        Platform::Teams => "teams",
    };
    let mut address = Url::parse(&service.at("/bots")).map_err(|_| unreadable(service.kind))?;
    address
        .path_segments_mut()
        .map_err(|()| unreadable(service.kind))?
        .push(platform)
        .push(&meeting.code);

    service.ask(client::delete(address)).await.map(drop)
}

pub async fn said(service: &Service, visit: &str) -> Result<Said, Trouble> {
    let answer = service
        .ask(client::get(service.at(&format!("/transcripts/by-id/{visit}"))))
        .await?;
    let segments = answer["segments"].as_array().ok_or_else(|| unreadable(service.kind))?;
    let mut lines: Vec<Line> = segments
        .iter()
        // The others were only guesses, and came again...
        .filter(|segment| segment["completed"] != false)
        .filter_map(|segment| {
            Some(Line {
                at: segment["start"].as_f64().unwrap_or_default(),
                speaker: segment["speaker"].as_str().unwrap_or_default().to_owned(),
                text: segment["text"].as_str()?.to_owned(),
            })
        })
        .collect();
    lines.sort_by(|one, other| one.at.total_cmp(&other.at));

    Ok(Said::All(joined(lines)))
}

pub async fn forget(service: &Service, visit: &str) -> Result<(), Trouble> {
    service
        .ask(client::delete(service.at(&format!("/meetings/{visit}"))))
        .await
        .map(drop)
}
