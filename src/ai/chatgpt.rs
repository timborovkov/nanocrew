//! Talks to OpenAI on someone's ChatGPT plan.
//!
//! The framework's OpenAI provider can't, because a plan only takes requests that aren't stored,
//! are streamed, leave out some fields and keep their tools in a namespace:
//! <https://developers.openai.com/siwc/token-sharing-open-source/preview-limitations>.

use std::collections::VecDeque;
use std::time::Duration;

use futures_util::{StreamExt, stream};
use laravel::ai::{
    AttachmentSource, ContentPart, FinishReason, Message, Overloaded, ProviderError, RateLimited, ReasoningEffort,
    ReplayBlock, ResponseFormat, Role, StepEvent, StepRequest, StepResponse, StepStream, TextProvider, ToolCall,
    ToolChoice, ToolDefinition, Usage,
};
use laravel::http::client::{self, StreamedResponse};
use laravel::time::ToSpan;
use serde_json::{Value, json};

use super::RunFailure;
use super::caching::first_message;
use super::chosen_model::plain_code;
use crate::actions::chatgpt;
use crate::services::chatgpt::API;
use crate::services::providers::Refusal;

const NAMESPACE: &str = "nanocrew";

pub struct ChatGpt {
    /// Asked for a token at every step, because a run can outlast one.
    pub connection_id: u64,
}

impl TextProvider for ChatGpt {
    async fn stream_step(&self, request: &StepRequest) -> laravel::Result<StepStream> {
        let no_sign_in = |refusal: Refusal| RunFailure::new(refusal.message, "there's no working ChatGPT sign-in");
        let token = chatgpt::token(self.connection_id).await?.map_err(no_sign_in)?;
        let mut response = send(request, &token).await?;

        // It may have been ended in ChatGPT, or only this token...
        if response.status() == 401 {
            let new = chatgpt::renew(self.connection_id, token).await?.map_err(no_sign_in)?;
            response = send(request, &new).await?;
        }

        let status = response.status().as_u16();

        if !response.successful() {
            let response = response.into_response().await?;
            let wait = response
                .header("retry-after")
                .and_then(|wait| wait.trim().parse().ok())
                .map(Duration::from_secs);
            let body = response.json().unwrap_or_default();

            return Err(failure(&request.provider, Some(status), wait, &body));
        }

        let reply = Reply::new(request);
        let events = stream::unfold((response.events(), reply), |(mut events, mut reply)| async {
            loop {
                if let Some(event) = reply.ready.pop_front() {
                    return Some((event, (events, reply)));
                }

                if reply.is_over {
                    return None;
                }

                match events.next().await {
                    // Whatever isn't JSON, such as a closing `[DONE]`, says nothing...
                    Some(Ok(event)) => reply.read(&event.json().unwrap_or_default()),
                    Some(Err(error)) => reply.fail(error.into()),
                    None => reply.break_off(),
                }
            }
        });

        Ok(events.boxed())
    }
}

async fn send(request: &StepRequest, token: &str) -> laravel::Result<StreamedResponse> {
    let mut call = client::post(format!("{API}/responses"))
        .token(token)
        // A model can think for minutes without a word...
        .timeout(5.minutes())
        .json(body(request));

    if let Some(timeout) = request.timeout {
        call = call.total_timeout(timeout);
    }

    Ok(call.stream().await?)
}

/// A reply as it comes in.
struct Reply {
    response: StepResponse,
    /// The piece of text being written.
    writing: Option<String>,
    refused: bool,
    ready: VecDeque<laravel::Result<StepEvent>>,
    is_over: bool,
}

impl Reply {
    fn new(request: &StepRequest) -> Self {
        Self {
            response: StepResponse::text("", &request.provider, &request.model),
            writing: None,
            refused: false,
            ready: VecDeque::new(),
            is_over: false,
        }
    }

    fn read(&mut self, event: &Value) {
        let text = |field: &str| event[field].as_str().unwrap_or_default().to_owned();

        match event["type"].as_str().unwrap_or_default() {
            kind @ ("response.output_text.delta" | "response.refusal.delta") => {
                let (id, delta) = (text("item_id"), text("delta"));
                self.refused |= kind == "response.refusal.delta";

                if self.writing.as_ref() != Some(&id) {
                    self.stop_writing();
                    self.writing = Some(id.clone());
                    self.push(StepEvent::TextStart { id: id.clone() });
                }

                self.response.text.push_str(&delta);
                self.push(StepEvent::TextDelta { id, delta });
            }
            "response.output_text.done" | "response.refusal.done" => self.stop_writing(),
            "response.output_item.done" => self.take_item(&event["item"]),
            "response.completed" | "response.incomplete" => self.finish(&event["response"]),
            "response.failed" => self.fail(failure(&self.response.provider, None, None, &event["response"])),
            "error" => {
                // Unlike the others, this one can have its code beside the type...
                let error = if event["error"].is_object() {
                    event
                } else {
                    &json!({ "error": event })
                };
                self.fail(failure(&self.response.provider, None, None, error));
            }
            _ => {}
        }
    }

    fn take_item(&mut self, item: &Value) {
        match item["type"].as_str().unwrap_or_default() {
            "function_call" => {
                let id = item["call_id"].as_str().unwrap_or_default().to_owned();
                let arguments = item["arguments"].as_str().unwrap_or_default();
                let call = ToolCall {
                    id: id.clone(),
                    name: item["name"].as_str().unwrap_or_default().to_owned(),
                    arguments: match arguments.trim() {
                        "" => json!({}),
                        text => serde_json::from_str(text).unwrap_or_else(|_| json!(text)),
                    },
                    result_id: Some(id),
                };

                self.response.tool_calls.push(call.clone());
                self.push(StepEvent::ToolCall(call));
            }
            // OpenAI keeps nothing, so its reasoning has to be sent back to it...
            "reasoning" if item["encrypted_content"].is_string() => {
                self.response.replay_blocks.push(ReplayBlock::new(item.clone()));
            }
            _ => {}
        }
    }

    fn finish(&mut self, response: &Value) {
        let status = response["status"].as_str().unwrap_or("completed");
        let cut_short = response["incomplete_details"]["reason"].as_str();
        let count = |path: &str| response["usage"].pointer(path).and_then(Value::as_u64);

        self.stop_writing();
        self.response.response_id = response["id"].as_str().map(str::to_owned);
        self.response.raw_finish_reason = Some(cut_short.unwrap_or(status).to_owned());
        self.response.finish_reason = match (cut_short, status) {
            _ if !self.response.tool_calls.is_empty() => FinishReason::ToolCalls,
            (Some("max_output_tokens"), _) => FinishReason::Length,
            (Some("content_filter"), _) => FinishReason::ContentFilter,
            (None, "completed") if self.refused => FinishReason::ContentFilter,
            (None, "completed") => FinishReason::Stop,
            _ => FinishReason::Unknown,
        };
        self.response.usage = Usage {
            input_tokens: count("/input_tokens").unwrap_or_default(),
            output_tokens: count("/output_tokens").unwrap_or_default(),
            cache_read_input_tokens: count("/input_tokens_details/cached_tokens"),
            cache_write_input_tokens: count("/input_tokens_details/cache_write_tokens"),
            reasoning_tokens: count("/output_tokens_details/reasoning_tokens"),
        };

        self.push(StepEvent::Finish(self.response.clone()));
        self.is_over = true;
    }

    fn stop_writing(&mut self) {
        if let Some(id) = self.writing.take() {
            self.push(StepEvent::TextEnd { id });
        }
    }

    fn break_off(&mut self) {
        let error = ProviderError::new(&self.response.provider, None, "the reply broke off", true);
        self.fail(error.into());
    }

    fn fail(&mut self, error: laravel::Error) {
        self.ready.push_back(Err(error));
        self.is_over = true;
    }

    fn push(&mut self, event: StepEvent) {
        self.ready.push_back(Ok(event));
    }
}

fn body(request: &StepRequest) -> Value {
    let instructions = request.instructions.as_deref().filter(|text| !text.is_empty());
    let messages = request
        .messages
        .iter()
        .flat_map(|message| input(message, &request.provider));
    let mut body = json!({
        "model": request.model,
        // Not in their own field, where newer models don't cache them...
        "input": instructions.map(first_message).into_iter().chain(messages).collect::<Vec<_>>(),
        "store": false,
        "stream": true,
        "include": ["reasoning.encrypted_content"],
    });

    let tools: Vec<Value> = request.tools.iter().filter_map(tool).collect();

    if !tools.is_empty() {
        body["tools"] = json!([{
            "type": "namespace",
            "name": NAMESPACE,
            "description": "What you can do.",
            "tools": tools,
        }]);
    }

    if let Some(choice) = &request.tool_choice {
        body["tool_choice"] = match choice {
            ToolChoice::Auto => json!("auto"),
            ToolChoice::None => json!("none"),
            ToolChoice::Required => json!("required"),
            ToolChoice::Tool(name) => json!({ "type": "function", "namespace": NAMESPACE, "name": name }),
        };
    }

    let effort = match request.reasoning {
        ReasoningEffort::ProviderDefault => None,
        ReasoningEffort::None => Some("none"),
        ReasoningEffort::Minimal => Some("minimal"),
        ReasoningEffort::Low => Some("low"),
        ReasoningEffort::Medium => Some("medium"),
        ReasoningEffort::High | ReasoningEffort::Max => Some("high"),
    };

    if let Some(effort) = effort {
        body["reasoning"] = json!({ "effort": effort });
    }

    if let ResponseFormat::JsonSchema { name, schema, .. } = &request.response_format {
        body["text"] = json!({
            "format": { "type": "json_schema", "name": name, "schema": schema, "strict": false },
        });
    }

    body
}

fn tool(tool: &ToolDefinition) -> Option<Value> {
    match tool {
        ToolDefinition::Function {
            name,
            description,
            parameters,
            ..
        } => Some(json!({
            "type": "function",
            "name": name,
            "description": description,
            "parameters": parameters,
            "strict": false,
        })),
        // Nanos never get the ones a provider runs...
        ToolDefinition::Provider(_) => None,
    }
}

/// A saved message in OpenAI's form.
fn input(message: &Message, provider: &str) -> Vec<Value> {
    match message.role {
        // Refused here. What the nano is told goes in the instructions...
        Role::System => Vec::new(),
        Role::User => {
            let content: Vec<Value> = message.content.iter().filter_map(user_content).collect();

            if content.is_empty() {
                Vec::new()
            } else {
                vec![json!({ "type": "message", "role": "user", "content": content })]
            }
        }
        Role::Assistant => {
            let mut items = Vec::new();

            // Only the account that got this reasoning can read it...
            if message.replay_provider.as_deref() == Some(provider) {
                items.extend(message.replay_blocks.iter().map(|block| block.data.clone()));
            }

            let text = message.text();

            if !text.is_empty() {
                items.push(json!({
                    "type": "message",
                    "role": "assistant",
                    "content": [{ "type": "output_text", "text": text }],
                }));
            }

            items.extend(message.tool_calls().map(|call| {
                json!({
                    "type": "function_call",
                    "call_id": call.result_id.as_deref().unwrap_or(&call.id),
                    "namespace": NAMESPACE,
                    "name": call.name,
                    "arguments": call.arguments.to_string(),
                })
            }));

            items
        }
        Role::Tool => message
            .tool_results_iter()
            .map(|result| {
                json!({
                    "type": "function_call_output",
                    "call_id": result.result_id.as_deref().unwrap_or(&result.id),
                    "output": result.output.as_text(),
                })
            })
            .collect(),
    }
}

fn user_content(part: &ContentPart) -> Option<Value> {
    let attachment = match part {
        ContentPart::Text { text } if !text.is_empty() => {
            return Some(json!({ "type": "input_text", "text": text }));
        }
        ContentPart::Attachment(attachment) => attachment,
        _ => return None,
    };

    let url = match &attachment.source {
        AttachmentSource::Base64 { data } => format!("data:{};base64,{data}", attachment.media_type),
        AttachmentSource::Url { url } => url.clone(),
        // The framework has read these by now...
        _ => return None,
    };

    Some(match (&attachment.source, attachment.is_image()) {
        (_, true) => json!({ "type": "input_image", "image_url": url }),
        (AttachmentSource::Url { .. }, false) => json!({ "type": "input_file", "file_url": url }),
        (_, false) => json!({
            "type": "input_file",
            "file_data": url,
            "filename": attachment.filename.as_deref().unwrap_or("file"),
        }),
    })
}

/// Say what an error means where only a plan has it. The rest is read like any provider's.
///
/// `wait` is how long OpenAI asked to be left alone.
fn failure(provider: &str, status: Option<u16>, wait: Option<Duration>, body: &Value) -> laravel::Error {
    let error = &body["error"];
    let code = error["code"].as_str().unwrap_or_default();
    let message = error["message"].as_str().or_else(|| body["detail"].as_str());
    let message = message.unwrap_or("the request failed");

    match (status, code) {
        (_, "subscription_sharing_usage_limit_exceeded") => RunFailure::new(
            "You've reached a limit of your ChatGPT plan, or the one you set for Nanocrew. Check both in ChatGPT's \
             settings, under Usage.",
            "the ChatGPT plan's limit was reached",
        )
        .into(),
        (_, "subscription_sharing_user_not_eligible") => RunFailure::new(
            "Your ChatGPT plan can't be used in other apps. Choose another model, or ask your workspace's admin.",
            "the ChatGPT plan isn't eligible",
        )
        .into(),
        (Some(401), _) => RunFailure::new(
            "ChatGPT didn't accept your sign-in. Sign in again in Settings, under Models.",
            format!("the ChatGPT sign-in was refused with code {}", plain_code(code)),
        )
        .into(),
        (Some(403), _) => RunFailure::new(
            "OpenAI doesn't let your ChatGPT plan be used for this. Choose another model.",
            format!("the ChatGPT plan was refused with code {}", plain_code(code)),
        )
        .into(),
        (Some(429), _) => RateLimited::new(provider, message, wait).into(),
        (Some(503), _) => Overloaded::new(provider, message, wait).into(),
        _ => {
            let failed = ProviderError::new(provider, status, message, status.is_none_or(|status| status >= 500));
            failed.with_code(code).into()
        }
    }
}
