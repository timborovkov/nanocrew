# Connect a model

Nanos think with a model from a provider you choose. Nanocrew asks for one after you sign up, and you can connect more in Settings, under Models: Anthropic, OpenAI, OpenRouter, Gemini, xAI, or any server that works like OpenAI's, such as Ollama. Then pick a model for all your nanos, or one for each.

While you're setting up, **Try it** asks the model one short question, so you know that it answers. Your provider may charge a tiny amount for that.

## What each model does

One provider is enough to start. Once it's connected, Nanocrew shows what does each job and you change only what you want different, while you set up or later in Settings, under Models:

| Job           | Without picking anything                                                                         |
| ------------- | ------------------------------------------------------------------------------------------------ |
| Thinking      | A model of the first provider you connect.                                                       |
| Pictures      | A model of the first one that has any. See [Pictures](#pictures).                                |
| Dictation     | The first of your providers that [can listen](voice.md), or else your browser, free.             |
| Reading aloud | The first that [can speak](voice.md#listen-to-an-answer), or else your device's own voice, free. |
| Voice chat    | Those two together. A real-time model costs more, so you pick that yourself.                     |

Everyone connects their own. A key is only used for the work of the person it belongs to.

## How much it thinks

Many models can be told how much to think before they answer. More effort is more careful, but slower, and uses more tokens. Pick Low, Medium or High for all your nanos in Settings, under Models, or for one in its profile. Until you do, each model goes by its own default.

Checking actions for you and summing up long conversations always take low effort, whatever you picked.

Nanocrew only tells a model what the [public list](configure.md) says it takes. For any other model, one on your own server, or with `MODEL_LIST_URL=off`, your choice changes nothing.

If you connect DeepSeek's own API as a server, its models answer without thinking first, because it refuses work with tools otherwise. Through OpenRouter they think.

## When a model doesn't answer

If a provider is busy or can't be reached, or a model breaks off or says nothing, a nano tries again up to three times. Each time it waits a bit longer, and nothing it did before is lost or done twice.

You can also pick a backup model in Settings, under Models. When yours still doesn't answer, has no credit left or turns the key down, your nanos finish what they're doing with the backup. The next task starts with your usual model again. There's no backup until you pick one, because its provider reads the work too and may cost you money.

## When a key ends

Some API keys only work until a certain day. OpenRouter says when, so Settings, under Models, shows it. For a key from another provider, you can enter the day yourself. That day only reminds you: a key goes on working for as long as its provider takes it.

- **A week before,** you get one [notification](notifications.md).
- **When the provider turns the key down,** your nanos stop using it, and you hear about it once. The key's card in Settings says so, and a dot on your account leads there. Your [backup model](#when-a-model-doesnt-answer) takes over if you picked one. Without one, nanos that use the key can't work, and your routines stay on but fail.
- **To go on,** make a new key and choose **Replace key**. Everything that used the old one uses the new one. If you changed something at the provider instead, press **Test**.

Sometimes a provider turns a request down without saying that the key is over, for example because the key may not do something. If that happens three times in a row, you get one notification, and the key's card says **Keeps failing**. After ten times in a row over at least a day, your nanos stop using the key, as above. One answer that works starts the count over.

An account without credit, a limit on how often you can ask, and a provider that's down don't count, because they pass.

Nanocrew renews your sign-in to ChatGPT by itself, also when no nano uses it for a while. If OpenAI ends it, you hear about it the same way.

## Pictures

Your nanos can make pictures, such as illustrations, logos and made-up photos, and change ones you send them. The first provider you connect that has a model for it brings one that costs a few cents for a usual picture. In Settings, under Models, you can pick another, or **None** to have no pictures. If you connected your providers before Nanocrew did this, pick one there.

| Provider              | Models                                                                                                                       |
| --------------------- | ---------------------------------------------------------------------------------------------------------------------------- |
| OpenRouter            | Any on its list, except free and batch ones. Only companies that don't train on what you send are asked.                     |
| OpenAI, Google Gemini | The ones on the list. Nanocrew knows what those cost, and your [spending limit](costs.md#set-a-limit) couldn't count others. |
| xAI                   | The ones on the list, or type another.                                                                                       |
| ChatGPT plan          | GPT Image 2, made by [Codex](#pictures-on-a-chatgpt-plan).                                                                   |
| Your own server       | Any that works like OpenAI's for pictures. What it costs isn't counted.                                                      |

Anthropic can't make pictures here. Your own server is never picked by itself.

- **What it costs.** Mostly a few cents, sometimes more than ten, depending on the model. It counts towards your spending limit, and the nano hears what each one cost.
- **At most 10 for each request**, over all the nanos that work on it.
- **Never twice.** One that fails isn't tried again by itself, because the provider may have charged for it. Your nano tells you, and you decide.
- **Where it goes.** The provider gets the description your nano writes, and the picture if you want one changed, without what a photo says about where it was taken. The new one is saved in the nano's files, in `pictures`, and the old one stays.
- **When it asks.** On Ask, before every picture. On Auto, the model that checks decides, or you do.

If you remove the connection, your nanos stop making pictures until you pick another model. None is ever used in its place.

## The model that checks actions

On Auto, a model checks what a nano wants to do before it does it. That's the same model the nano uses, so there's nothing to set up. It costs a little for each check.

You can pick another one in Settings, under Approvals. Its provider then reads what it checks. If you remove it later, each nano's own model does the checks again.

When the one that checks doesn't answer, your [backup model](#when-a-model-doesnt-answer) does it. Without one, you're asked.

## Models for certain tasks

Some models are better at code, others at texts, and a second one often sees what the first one missed. In Settings, under Models, you can pick one for each of these. It then does that work for all your nanos, also for those with a model of their own:

- **Coding.** Nanos have it write and change code that takes more than a few lines, also for artifacts. [Coding agents](coding.md) such as Claude Code aren't part of this, and use their own models.
- **Writing.** Nanos have it write what others will read, such as an article, a newsletter or an important mail. They tell it who it's for, the tone and the facts. The more a nano knows of how you like your texts, the better this gets, so show it a few that you wrote.
- **Review.** It checks whether a nano is done with what it [keeps at](using.md). Nanos also have it look at bigger work before they say it's done, and whenever you ask for a review. It can't edit files. If you always allow commands, it can run those, and it's told to change nothing with them.

Each of these works as a [subagent](using.md#several-nanos), which only knows what the nano tells it. Subagents can't ask you anything, so on Ask and Auto they can't save files unless you always allow that. The nano then gets the code or text in the subagent's report, up to about 24,000 characters, and saves it itself. That costs a bit more, because the nano writes all of it once more. Once subagents may save files, an artifact is made straight from the file. For more code than that, always allow writing and editing files and running commands, or use a [coding agent](coding.md).

In the chat, the line of a subagent says what it's for and which model did the work. Only you see the model. On a phone, open the line to see which one.

Its provider reads that work, and handing it over costs a bit more than having one model do everything. It thinks as much as you chose for the nano. When it doesn't answer, your [backup model](#when-a-model-doesnt-answer) takes over. Where you picked none, or once you remove its provider, the nano's own model does the work.

## How much a model can read

Each model can only read so much at once. Nanocrew knows how much from the [public list](configure.md) or from your own model server, and learns it when a provider says that something was too long. Without any of that, it goes by 128,000 tokens.

A model on your own server is often loaded with less room than it was made for. Give it at least 32,000 tokens, or nanos with many tools have little left to work with.

When a chat gets long, a nano first shortens what its tools returned a while ago. If that isn't enough, it sums up the older part and goes on from there. If the model gives no summary, it goes on with an excerpt. What people wrote stays word for word. Nothing is deleted from the chat.

You choose when that happens in Settings, under Models, with "Summarise long chats at". It's for all work nanos do for you, whichever model does it:

- **Automatic** is at 40% of what the model can read, but at least 150,000 tokens and at most 300,000. With a model that reads 200,000 or less, it's at 60 to 70%, because that leaves room for an answer.
- **20% to 80%** is of what the model can read, without those limits, but at least 40,000 tokens. A small model does it earlier than what you picked if it needs the room for an answer.

Later means that a nano has more of the chat in mind word for word. But all of it is read, and paid for, again in each step, and models get worse at finding things in very long chats. The page says how many tokens each choice comes to with your main model.

## Tools on demand

Nanos have many tools, and everything about them goes to the model in each step. So a nano only gets those it needs in most chats, and the names of the others: routines, artifacts, lists, tasks, managing other nanos, code workplaces, recording and the desktop. It looks up the rest when it needs them, like those of [connected apps](connections.md) that have many. That makes a usual chat cheaper. It changes nothing about what a nano may do or what asks you first.

A small model may not think of looking them up. Then set `TOOLS_ON_DEMAND=false` in `.env`, and nanos get all of their own tools each time.

## A ChatGPT plan

With a Go, Plus, Pro or Business plan you don't need a key. Choose ChatGPT plan among the providers and sign in. This uses OpenAI's [sign-in for open-source apps](https://developers.openai.com/siwc/token-sharing-open-source), which is a preview.

OpenAI lets other apps use a plan [only for text](https://developers.openai.com/siwc/token-sharing-open-source/preview-limitations). So a plan covers these:

- **Thinking**, and everything else your nanos do in text.
- **Pictures**, through Codex. [One more sign-in](#pictures-on-a-chatgpt-plan) is needed.
- **Not dictation, reading aloud or real-time voice chats.** They work all the same, with your browser and your device's own voice, both free. For better ones, connect OpenRouter, xAI or Gemini too.

### Pictures on a ChatGPT plan

Codex, OpenAI's coding agent, makes pictures on a plan. So Nanocrew has it make yours, on your [coding computer](coding.md). Press **Sign in to Codex** in Settings, under Models, and follow [the steps](coding.md#sign-in). Computers need [internet access](computers.md#internet-access) for it.

Pictures use the plan's Codex limits [three to five times faster](https://learn.chatgpt.com/docs/pricing#image-generation-usage-limits) than text does, and the free plan has none. When you reach a limit, your nano says so. Codex gets the description your nano writes and the picture to change, but no way to run commands.

### Signing in

OpenAI only sends you back to `127.0.0.1`. So if Nanocrew runs on another machine, your browser ends up at a page that can't load. Copy that page's address into Nanocrew to finish.

A sign-in is only ever used for its owner's nanos. To end it, remove it in Settings, under Models, or disconnect Nanocrew in ChatGPT's settings.

A paid or hosted service built on Nanocrew needs OpenAI's approval first.

## A Claude plan

Nanos need an API key for Claude. You can't sign in with a Claude plan, because Anthropic [doesn't let other apps offer that](https://code.claude.com/docs/en/legal-and-compliance#authentication-and-credential-use).

But Max, Ultra and Team plans include [API credits each month](https://platform.claude.com/docs/en/about-claude/api-credits-for-subscribers), and your nanos can use those:

1. In Claude's settings, under Billing, press **Link organization** and pick an organization in the Claude Console. You can't change it yourself later.
2. Make an API key in that same organization.
3. In Nanocrew, connect Anthropic with that key in Settings, under Models.

What you don't use expires at the end of each billing month. When the credits run out, Claude stops answering until the next ones come, unless you bought more. A [backup model](#when-a-model-doesnt-answer) can step in. Nanocrew doesn't know about the credits, so what they pay for still counts as [spent](costs.md).

Claude Code is different. You [sign in to it](coding.md#sign-in) with your plan, and it uses the plan's own limits, not these credits.

## Ollama

Ollama on the same machine is at `http://host.docker.internal:11434/v1`, once it [listens on more than localhost](https://docs.ollama.com/faq). If you run Nanocrew [from source](development.md) without Docker Compose, it's at `http://localhost:11434/v1`.

Only the first account can connect a model server on Nanocrew's own network. Others need a public `https://` address.

## A model for the whole server

You can also put a key in [`.env`](configure.md):

```sh
ANTHROPIC_API_KEY=
```

The [AI docs](https://laravel.com/rust/docs/ai) list the other providers and their settings. With keys for several, also say which one to use, like `AI_PROVIDER=anthropic`. Until you do, the server has no model, and its log says so. A server without a key, such as Ollama, always needs `AI_PROVIDER`. Only the first account can use that model, unless you set `SHARE_SERVER_MODEL=true`. Then everyone on the install uses it at your cost.
