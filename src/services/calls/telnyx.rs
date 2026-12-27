//! Calls through Telnyx. It reads almost the same XML as Twilio, and keeps where to ask for it in an application,
//! which has to exist before anyone can be called.

use std::fmt::Write;

use laravel::http::client;
use laravel::http::client::reqwest::Url;
use serde_json::{Value, json};

use super::incoming::{Answer, CODE_DIGITS, Said, TO_NANO, TYPES_WITHIN};
use super::twilio::state;
use super::{Ours, Outgoing, Prepared, RING_SECONDS, State, escaped};
use crate::services::chat_apps::Refusal;
use crate::services::telnyx::{Api, id, is_id};

/// An account at Telnyx, with what was set up there for us.
pub struct Line {
    pub api: Api,
    pub account: String,
    pub application: String,
}

impl Line {
    /// Find or make what calls take: the account's own ID, and an application that asks us what to do.
    pub(super) async fn prepare(&self, ours: &Ours<'_>) -> Result<Result<Prepared, &'static str>, Refusal> {
        let Some(entry) = self.api.entry().await? else {
            return Ok(Err("That number isn’t in this Telnyx account."));
        };

        if entry["status"].as_str().is_some_and(|status| status != "active") {
            return Ok(Err("That number isn’t active at Telnyx yet."));
        }

        let Some(account) = self.find_account(&entry).await? else {
            return Ok(Err(
                "Telnyx doesn’t say which account this API key is for. Make one there as the account’s owner.",
            ));
        };
        let profiles = self
            .api
            .get("outbound_voice_profiles", &[("page[size]", "100")])
            .await?;
        let Some(profile) = profiles["data"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|profile| profile["enabled"] != false)
        else {
            return Ok(Err(
                "This Telnyx account can’t call anyone yet. Make an outbound voice profile there, under Voice, with the countries that nanos may call.",
            ));
        };
        let application = self.set_up(ours.incoming, id(profile)?).await?;

        Ok(Ok(Prepared {
            account,
            application: Some(application),
        }))
    }

    /// Which account the key is for. Telnyx has it in two places that can differ for someone who was invited to one,
    /// and answers only for the right one.
    async fn find_account(&self, entry: &Value) -> Result<Option<String>, Refusal> {
        let settings = self.api.messaging(entry).await?;
        let mut candidates = vec![settings["organization_id"].clone()];

        // Not every key may read this...
        if let Ok(mut profile) = self.api.get("user_profile", &[]).await {
            candidates.push(profile["data"]["user_id"].take());
        }

        for candidate in &candidates {
            let Some(account) = candidate.as_str().filter(|id| is_id(id)) else {
                continue;
            };

            match self
                .api
                .get(&format!("texml/Accounts/{account}/Calls"), &[("PageSize", "1")])
                .await
            {
                Ok(_) => return Ok(Some(account.to_owned())),
                Err(Refusal::Rejected(_) | Refusal::NotAllowed) => {}
                Err(refusal) => return Err(refusal),
            }
        }

        Ok(None)
    }

    /// The application that asks this address, which is made if there's none.
    async fn set_up(&self, address: &str, profile: &str) -> Result<String, Refusal> {
        let all = self.api.get("texml_applications", &[("page[size]", "250")]).await?;
        let found = all["data"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|application| application["voice_url"] == address);
        let host = Url::parse(address)
            .ok()
            .and_then(|address| address.host_str().map(ToOwned::to_owned))
            .unwrap_or_default();
        // One that someone chose there stays...
        let profile = found
            .and_then(|found| found["outbound"]["outbound_voice_profile_id"].as_str())
            .filter(|id| !id.is_empty())
            .unwrap_or(profile);
        let name = found
            .and_then(|found| found["friendly_name"].as_str())
            .map_or_else(|| format!("Nanocrew {host}"), ToOwned::to_owned);
        let wanted = json!({
            "friendly_name": name,
            "active": true,
            "voice_url": address,
            "voice_method": "post",
            "outbound": { "outbound_voice_profile_id": profile },
        });
        let request = match found {
            Some(found) => client::patch(self.api.to(&format!("texml_applications/{}", id(found)?), &[])?),
            None => client::post(self.api.to("texml_applications", &[])?),
        };
        let saved = self.api.send(request.json(wanted)).await?;

        id(&saved["data"]).map(ToOwned::to_owned)
    }

    pub(super) async fn ring(&self, call: &Outgoing<'_>) -> Result<String, Refusal> {
        if !is_id(&self.application) {
            return Err(Refusal::Rejected("calls have to be set up again".to_owned()));
        }

        let answer = self
            .api
            .send(
                client::post(self.api.to(&format!("texml/calls/{}", self.application), &[])?).json(json!({
                    "From": self.api.keys.number,
                    "To": call.to,
                    "Texml": texml_of(&format!("<Connect>{}</Connect>", stream(call.line, call.call, call.token))),
                    "Timeout": RING_SECONDS,
                    "TimeLimit": call.most_seconds,
                })),
            )
            .await?;

        answer["call_sid"]
            .as_str()
            .filter(|sid| is_call(sid))
            .map(ToOwned::to_owned)
            .ok_or(Refusal::Down)
    }

    pub(super) async fn state(&self, sid: &str) -> Result<Option<State>, Refusal> {
        Ok(state(&self.api.get(&self.place(sid)?, &[]).await?))
    }

    pub(super) async fn hang_up(&self, sid: &str) -> Result<(), Refusal> {
        let ended = self
            .api
            .send(client::post(self.api.to(&self.place(sid)?, &[])?).form([("Status", "completed")]))
            .await;

        match ended {
            // It says the same for one that's over. What it knows of that can be a while behind, except that nobody
            // answered yet...
            Err(Refusal::Rejected(why)) => match self.state(sid).await {
                Ok(Some(State::Ringing)) => Err(Refusal::Rejected(why)),
                _ => Ok(()),
            },
            ended => ended.map(drop),
        }
    }

    /// Have calls to the number go to our application.
    pub(super) async fn answer(&self) -> Result<(), Refusal> {
        match self.api.entry().await? {
            Some(entry) => self.send_calls_to(&entry, &self.application).await,
            None => Err(Refusal::Rejected("the number isn’t in this account".to_owned())),
        }
    }

    pub(super) async fn stop_answering(&self) -> Result<(), Refusal> {
        match self.api.entry().await? {
            Some(entry) if entry["connection_id"] == self.application.as_str() => self.send_calls_to(&entry, "").await,
            _ => Ok(()),
        }
    }

    async fn send_calls_to(&self, entry: &Value, application: &str) -> Result<(), Refusal> {
        self.api
            .send(
                client::patch(self.api.to(&format!("phone_numbers/{}", id(entry)?), &[])?)
                    .json(json!({ "connection_id": application })),
            )
            .await
            .map(drop)
    }

    /// Where a call is. It becomes part of an address, so only what looks like one will do.
    fn place(&self, sid: &str) -> Result<String, Refusal> {
        (is_call(sid) && is_id(&self.account))
            .then(|| format!("texml/Accounts/{}/Calls/{sid}", self.account))
            .ok_or_else(|| Refusal::Rejected("no such call".to_owned()))
    }
}

/// Such as `v3:MdI91X4lWFEs7IgbBEOT9M4AigoY08M0WWZFISt1Yw2axZ_IiE4pqg`.
fn is_call(sid: &str) -> bool {
    (8..=250).contains(&sid.len())
        && sid
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-_:=".contains(&byte))
}

fn texml_of(verbs: &str) -> String {
    format!(r#"<?xml version="1.0" encoding="UTF-8"?><Response>{verbs}</Response>"#)
}

/// What Telnyx does with a call next.
pub(super) fn texml(answer: &Answer<'_>) -> String {
    let say = |said: &Said| format!(r#"<Say voice="alice" language="en-US">{}</Say>"#, escaped(said.words()));
    let mut verbs = String::new();
    // It's written into memory, which doesn't fail...
    let _ = match answer {
        Answer::Say(said) => write!(verbs, "{}<Hangup/>", say(said)),
        // Whoever types nothing may not come to the address...
        Answer::AskCode { say: said, then } => write!(
            verbs,
            r#"<Gather input="dtmf" numDigits="{CODE_DIGITS}" timeout="{TYPES_WITHIN}" method="POST" action="{}">{}</Gather>{}<Hangup/>"#,
            escaped(then),
            say(said),
            say(&Said::Goodbye),
        ),
        Answer::Connect { line, token } => {
            write!(verbs, "<Connect>{}</Connect><Hangup/>", stream(line, TO_NANO, token))
        }
    };

    texml_of(&verbs)
}

/// The line, with what it's for in its address, because Telnyx keeps that as it is. Once it's closed it stays closed.
fn stream(line: &Url, call: &str, token: &str) -> String {
    let mut line = line.clone();
    line.query_pairs_mut()
        .append_pair("call", call)
        .append_pair("token", token);

    format!(
        r#"<Stream url="{}" track="inbound_track" codec="PCMU" bidirectionalMode="rtp" bidirectionalCodec="PCMU" enableReconnect="false"/>"#,
        escaped(line.as_str())
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_telnyx_does_cannot_be_written_into() {
        let line = Url::parse("wss://crew.test/api/calls/line").expect("an address");
        let opened = texml(&Answer::Connect {
            line: &line,
            token: r#"a&b"/><Hangup/>"#,
        });
        assert!(
            opened
                .contains(r#"url="wss://crew.test/api/calls/line?call=nano&amp;token=a%26b%22%2F%3E%3CHangup%2F%3E""#),
            "{opened}"
        );

        let said = texml(&Answer::Say(Said::Other("</Say><Dial>1</Dial>".to_owned())));
        assert!(said.contains("&lt;/Say&gt;&lt;Dial&gt;"), "{said}");
    }

    #[test]
    fn only_a_real_call_becomes_an_address() {
        assert!(is_call("v3:MdI91X4lWFEs7IgbBEOT9M4AigoY08M0WWZFISt1Yw2axZ_IiE4pqg"));

        for other in ["", "v3:1", "v3:aaaaaaaa/../b", "v3:aaaaaaaa?b=c"] {
            assert!(!is_call(other), "{other}");
        }
    }
}
