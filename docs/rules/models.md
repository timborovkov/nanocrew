---
paths:
    - 'src/ai/{chosen_model,caching,chatgpt,mod}.rs'
    - 'src/actions/{expiries,making_pictures,plan_pictures,models,special_models,chatgpt,spending,usage,voice,spoken_languages,readings,live_voice,telemetry}.rs'
    - 'src/services/{providers,prices,image_models,chatgpt,error_reports,ai_traces}.rs'
    - 'src/services/voice/**'
    - 'src/models/{model_connection,special_model,usage_record,usage_report,voice_choice,speech_pack}.rs'
    - 'src/http/handlers/{model*,usage,spending_limits,pauses,readings,dictations,spoken_languages,live_voice}.rs'
    - 'vendor/tinyasr/**'
    - 'telemetry/**'
---

# Models, what they cost and what leaves an install

## Models and what they cost

- A provider key never leaves the server. A model hears about someone's connections only by `models::names_for_models`, because a label can have an email or the end of a key in it. Props get `ConnectionCard`, and errors go through `ChosenModel::explain`, which drops the provider's own words.
- Only a provider that turns a key down ends it: at once if it says so clearly (`providers::refuses_key`), and after ten unclear failures in a row over a day (`KeyTrouble::Unsure`). A day that's over, a limit, an empty account or a provider that's down never count. `actions::expiries::refused` saves that for one `version` of the key, with the notice in the same transaction. A new way to ask a provider calls `expiries::failed` or `expiries::worked` with what came of it, and gets its key from `chosen_model::access`, which gives none that has ended. Only what tries a key out uses `access_to_try`.
- Ask a model only through `ChosenModel::apply`, which writes down what it took in `usage_records` for the run's person. What a provider says an answer cost counts (`prices::told`). The others get a price later, in the `price-usage` tick, because a run never waits for one. A record keeps its price, and outlives its nano. Use on a ChatGPT plan is never added to what someone spent.
- A model for one kind of work (`Specialty`, in `special_models`) is only ever one that the run's person picked. `ChosenModel::for_run` is the one place that decides what a run begins with, by the kind of its subagent. Only its person sees its name (`Shown::of`). A task never changes the model in the middle of a chat, because the new one would have to read all of it again.
- How much a model thinks is its person's choice (`Effort`), and only `ChosenModel::apply` tells it. Checks and summaries take low effort. A model only gets a level that the public list names for it, because others refuse the whole request, and Claude's thinking is never turned on or off with it.
- When a chat is summed up is the choice of the run's person (`User::summarize_at`), or goes by the model's window. Only `Limits::full` works it out, also for the page in Settings, and it always leaves room for an answer.
- What a provider needs to keep the start of a chat is up to `ai::caching`, by the provider of the model that's asked. Only providers whose documentation says so get a key for each conversation (`fields_for`), because others may refuse the whole request for it. It's a hash for one conversation and one person. Never log it or put anything readable in it.
- What goes to a model starts the same in each step and run, unless something about it changed. So anything that changes by itself, such as a time or what a nano remembers, goes with the latest message, and lists have a fixed order.
- Trying out a model (`welcome::test_model`) is for no nano, and goes through `ChosenModel::apply` like any other request.
- What someone may spend, and whether they paused their nanos, is checked by `spending::before_asking` right before every request to a model: in `Meter::middleware`, `voice::hear`, `readings::read` and `making_pictures::make`. A new way to ask one calls it too. Both are one person's, and only hold back work for them.
- A limit only holds back a provider that costs money (`prices::is_paid`), and a pause holds back everything. What starts by itself asks `spending::hold_on` first, as `routine_runs::queue` and `goals::go_on_due` do, so it doesn't fail each time.
- `spending::pause` ends all of someone's work, and pauses what their nanos keep at (`goals::stop_all`), in the transaction that saves the pause. After that it has them leave their meetings. Setting a limit or letting nanos go on saves in `Login::transaction`.
- What someone says goes only where they were told, and only through `voice::hear` in `actions/voice.rs`. If the model they picked is gone, never use another one. Sound is never kept or logged, and a provider's own words about it aren't shown.
- What this server writes down itself goes through `services::voice::here`, and a recording is only ever decoded in its own process with limits. Its models come from one fixed version with known hashes, never from an address someone gave. Only whoever runs the install adds or removes languages. Nothing else steps in for it or the other way around, except that it listens for people who picked nothing and have no connection that can.
- What a nano wrote is only read aloud through `actions/readings.rs`, by the same rules. The browser sends a message's key and never its text. In the interface, everything that's heard goes through `lib/aloud.ts`, so only one thing is at a time, and nothing while the microphone listens.
- Pictures are only made through `actions::making_pictures`, with the model the run's person picked for that, and never with another one. Each is counted before it's asked for (`paid_pictures`), for all of a `chain` together, and asked for once: one that failed may have been charged. A model whose price nobody tells can't be picked (`image_models::has_price`), except on someone's own server. Someone's first provider that has a usual one (`image_models::usual`) brings it, and after that only they change it.
- On a ChatGPT plan, pictures are only made by Codex itself (`actions::plan_pictures`), on the coding computer of the run's person. OpenAI allows a plan's sign-in for nothing but text, so never use it for pictures or sound. What to draw can be a stranger's words, and their sign-ins are there. So Codex gets no shell, no apps and nothing it may write to, and only the fixed script's own word is read, never what Codex said.
- A ChatGPT plan never answers a guest, because OpenAI's terms forbid using it for others. What's asked for someone who isn't the run's person goes through `ChosenModel::may_answer_guests`.
- A ChatGPT plan only takes requests shaped as in `ai/chatgpt.rs`, and only through OpenAI's sign-in for open-source apps. Never use the Codex client ID or ChatGPT's own endpoints. Its tokens change on every refresh, so get one with `actions::chatgpt::token` for each request, and hold `changing` when you save an account.

## What Nanocrew reports

- The usage report has counts and names from fixed or public lists, never anything someone typed. A model that isn't on the public list is `other`, and an error has its type and place, never its message. A new field goes into `docs/telemetry.md`, `telemetry/src/report.ts` and `tests/fixtures/usage-report.json`, which both sides are tested with.
- Nothing is sent before the notice was on the screen of whoever runs the install, and what they see in Settings comes from the function that makes the real one (`telemetry::build`).
- Sentry only gets the words of errors we wrote (`error_reports::message`). So never put into an error of our own what someone wrote.
- Traces have everyone's words, so they're off until someone sets an address, and Settings tells everyone where they go. They leave only through `ai_traces`, which takes out keys first. Never turn on the framework's OpenTelemetry.
- Whatever goes wrong while sending any of them is a line in the log, never an error, or it would report itself.
