use laravel::http::client;
use laravel::http::client::reqwest::Url;
use serde_json::{Value, json};

use super::link::Link;
use super::{LONGEST, Line, PATIENCE, Said, Seen, Service, Trouble, Visit, ask, id, joined, unreadable};
use crate::models::{Meeting, MeetingService};

/// A key belongs to one of these, and the others don't know it.
const REGIONS: [&str; 4] = ["eu-central-1", "us-west-2", "us-east-1", "ap-northeast-1"];

const HELLO: &str = "Hi, I’m an AI. I write down what’s said here for the person who asked me to come. If you’d rather \
    I didn’t, please remove me.";

/// What we call a visit there, to find it again if the answer got lost.
const OURS: &str = "nanocrew_meeting";

pub async fn find_region(key: &str) -> Result<String, Trouble> {
    for region in REGIONS {
        let service = Service::new(
            MeetingService::Recall,
            format!("https://{region}.recall.ai/api/v1"),
            key.to_owned(),
        );

        match service.ask(client::get(service.at("/bot/"))).await {
            Ok(_) => return Ok(service.address),
            Err(Trouble::BadKey) => {}
            Err(trouble) => return Err(trouble),
        }
    }

    Err(Trouble::BadKey)
}

pub async fn send(service: &Service, link: &Link, name: &str, ours: u64) -> Result<Visit, Trouble> {
    let body = json!({
        "meeting_url": link.url,
        "bot_name": name,
        "metadata": { OURS: ours.to_string() },
        "chat": { "on_bot_join": { "send_to": "everyone", "message": HELLO } },
        // Only what's said counts. It's deleted as soon as that's here, and this is for when that fails...
        "recording_config": {
            "video_mixed_layout": "audio_only",
            "retention": { "type": "timed", "hours": 24 },
        },
        "automatic_leave": {
            "waiting_room_timeout": PATIENCE.as_secs(),
            "noone_joined_timeout": PATIENCE.as_secs(),
            "everyone_left_timeout": { "timeout": 30, "activate_after": 30 },
            "in_call_recording_timeout": LONGEST.as_secs(),
        },
    });
    let answer = service.ask(client::post(service.at("/bot/")).json(body)).await?;

    Ok(Visit {
        id: id(&answer["id"]).ok_or_else(|| unreadable(service.kind))?,
        code: None,
    })
}

async fn bot(service: &Service, visit: &str) -> Result<Value, Trouble> {
    service.ask(client::get(service.at(&format!("/bot/{visit}/")))).await
}

pub async fn look(service: &Service, visit: &str) -> Result<Seen, Trouble> {
    let answer = bot(service, visit).await?;

    Ok(seen(answer["status_changes"].as_array().map_or(&[], Vec::as_slice)))
}

fn seen(changes: &[Value]) -> Seen {
    let Some(last) = changes.last() else {
        return Seen::Joining;
    };
    let code = last["code"].as_str().unwrap_or_default();

    match code {
        "in_waiting_room" => Seen::Waiting,
        "in_call_not_recording" | "recording_permission_allowed" | "in_call_recording" => Seen::Listening,
        "recording_permission_denied" => Seen::Listening,
        "call_ended" | "recording_done" | "done" | "fatal" => Seen::Over(problem(changes)),
        _ => Seen::Joining,
    }
}

/// Why there's nothing to hear. What ends a call after it began to listen doesn't count.
fn problem(changes: &[Value]) -> Option<&'static str> {
    if changes.iter().any(|change| change["code"] == "in_call_recording") {
        return None;
    }

    if changes
        .iter()
        .any(|change| change["code"] == "recording_permission_denied")
    {
        return Some("The host didn’t let it record.");
    }

    let why = changes
        .iter()
        .rev()
        .find_map(|change| change["sub_code"].as_str())
        .unwrap_or_default();

    Some(match why {
        "bot_kicked_from_waiting_room" => "Someone in the meeting turned it away.",
        why if why.contains("waiting_room") => "Nobody let it in.",
        why if why.contains("not_started") => "The meeting hasn’t started yet.",
        why if why.contains("not_found") => "Recall.ai couldn’t find a meeting at that link.",
        "meeting_ended" => "The meeting is over already.",
        why if why.contains("sign") || why.contains("login") => "The meeting only lets in people who are signed in.",
        why if why.contains("password") || why.contains("passcode") => "The link has no passcode, or a wrong one.",
        "timeout_exceeded_noone_joined" => "Nobody else was there.",
        _ => "It couldn’t get into the meeting.",
    })
}

pub async fn leave(service: &Service, meeting: &Meeting) -> Result<(), Trouble> {
    let visit = match &meeting.visit {
        Some(visit) => visit.clone(),
        // It may be there although nobody heard back...
        None => match find(service, meeting.id).await? {
            Some(visit) => visit,
            None => return Ok(()),
        },
    };
    let address = service.at(&format!("/bot/{visit}/leave_call/"));

    match service.ask(client::post(address)).await {
        // It's not in a call, or not any more...
        Err(Trouble::Refused(_)) => Ok(()),
        left => left.map(drop),
    }
}

async fn find(service: &Service, ours: u64) -> Result<Option<String>, Trouble> {
    let ours = ours.to_string();
    let mut address = Url::parse(&service.at("/bot/")).map_err(|_| unreadable(service.kind))?;
    address
        .query_pairs_mut()
        .append_pair(&format!("metadata__{OURS}"), &ours);
    let answer = service.ask(client::get(address)).await?;

    Ok(answer["results"]
        .as_array()
        .into_iter()
        .flatten()
        // It could ignore what it's asked for, and tell about someone else's...
        .find(|bot| bot["metadata"][OURS] == ours)
        .and_then(|bot| id(&bot["id"])))
}

/// It writes down what was said only once it's asked to, after the meeting.
pub async fn said(service: &Service, visit: &str) -> Result<Said, Trouble> {
    let bot = bot(service, visit).await?;
    let recordings = bot["recordings"].as_array().map_or(&[][..], Vec::as_slice);
    let is_over = bot["status_changes"]
        .as_array()
        .and_then(|changes| changes.last())
        .is_some_and(|last| last["code"] == "done" || last["code"] == "fatal");

    let Some(recording) = recordings
        .iter()
        .find(|recording| recording["status"]["code"] == "done")
    else {
        let is_coming = !is_over || recordings.iter().any(|one| one["status"]["code"] == "processing");

        return Ok(if is_coming { Said::NotYet } else { Said::All(Vec::new()) });
    };
    let recording = id(&recording["id"]).ok_or_else(|| unreadable(service.kind))?;
    let listed = service
        .ask(client::get(
            service.at(&format!("/transcript/?recording_id={recording}")),
        ))
        .await?;
    let found = listed["results"].as_array().map_or(&[][..], Vec::as_slice);
    let is = |code: &'static str| move |one: &&Value| one["status"]["code"] == code;

    if let Some(done) = found.iter().find(is("done")) {
        let place = done["data"]["download_url"]
            .as_str()
            .filter(|place| is_theirs(place))
            .ok_or_else(|| unreadable(service.kind))?;

        // Whoever has this address may read it, so the key stays here...
        let words = ask(service.kind, client::get(place).redact_url()).await?;

        return Ok(Said::All(lines(&words).ok_or_else(|| unreadable(service.kind))?));
    }

    if found.iter().any(|one| is("processing")(&one)) {
        return Ok(Said::NotYet);
    }

    if !found.is_empty() {
        return Err(Trouble::Refused(
            "Recall.ai couldn’t write down what was said.".to_owned(),
        ));
    }

    let body = json!({
        "provider": { "recallai_async": { "language_code": "auto" } },
        "diarization": { "use_separate_streams_when_available": true },
    });
    let address = service.at(&format!("/recording/{recording}/create_transcript/"));
    service.ask(client::post(address).json(body)).await?;

    Ok(Said::NotYet)
}

/// Where the words may be fetched from. Any other address would be one that someone made up.
fn is_theirs(place: &str) -> bool {
    Url::parse(place).is_ok_and(|url| {
        url.scheme() == "https"
            && url.port().is_none()
            && url
                .host_str()
                .is_some_and(|host| host.ends_with(".recall.ai") || host.ends_with(".amazonaws.com"))
    })
}

fn lines(words: &Value) -> Option<Vec<Line>> {
    let parts = words.as_array()?.iter().map(|part| {
        let words = part["words"].as_array().map_or(&[][..], Vec::as_slice);
        let text: Vec<&str> = words.iter().filter_map(|word| word["text"].as_str()).collect();

        Line {
            at: words
                .first()
                .and_then(|word| word["start_timestamp"]["relative"].as_f64())
                .unwrap_or_default(),
            speaker: part["participant"]["name"].as_str().unwrap_or_default().to_owned(),
            text: text.join(" "),
        }
    });

    Some(joined(parts))
}

pub async fn forget(service: &Service, visit: &str) -> Result<(), Trouble> {
    let bot = bot(service, visit).await?;

    for recording in bot["recordings"].as_array().into_iter().flatten() {
        let recording = id(&recording["id"]).ok_or_else(|| unreadable(service.kind))?;
        let forgotten = service
            .ask(client::delete(service.at(&format!("/recording/{recording}/"))))
            .await;

        match forgotten {
            Ok(_) | Err(Trouble::Gone) => {}
            Err(trouble) => return Err(trouble),
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn changes(codes: &[(&str, Option<&str>)]) -> Vec<Value> {
        codes
            .iter()
            .map(|(code, sub_code)| json!({ "code": code, "sub_code": sub_code }))
            .collect()
    }

    #[test]
    fn what_happened_last_says_how_far_it_is() {
        for (codes, expected) in [
            (vec![], Seen::Joining),
            (vec![("joining_call", None)], Seen::Joining),
            (vec![("something_new", None)], Seen::Joining),
            (vec![("in_waiting_room", None)], Seen::Waiting),
            (vec![("in_call_recording", None)], Seen::Listening),
            (
                vec![
                    ("in_call_recording", None),
                    ("call_ended", Some("bot_kicked_from_call")),
                    ("done", None),
                ],
                Seen::Over(None),
            ),
            (
                vec![
                    ("in_waiting_room", None),
                    ("call_ended", Some("timeout_exceeded_waiting_room")),
                    ("done", None),
                ],
                Seen::Over(Some("Nobody let it in.")),
            ),
            (
                vec![("joining_call", None), ("fatal", Some("meeting_not_found"))],
                Seen::Over(Some("Recall.ai couldn’t find a meeting at that link.")),
            ),
        ] {
            assert_eq!(seen(&changes(&codes)), expected, "{codes:?}");
        }
    }

    #[test]
    fn words_only_come_from_their_own_places() {
        for (place, expected) in [
            ("https://us-west-2-recallai.s3.amazonaws.com/a?sig=b", true),
            ("https://eu-central-1.recall.ai/a", true),
            ("http://eu-central-1.recall.ai/a", false),
            ("https://recall.ai.evil.test/a", false),
            ("https://evilrecall.ai/a", false),
            ("https://127.0.0.1/a", false),
        ] {
            assert_eq!(is_theirs(place), expected, "{place}");
        }
    }
}
