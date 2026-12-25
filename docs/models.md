# Connect a model

Nanos think with a model from a provider you choose. Nanocrew asks for one after you sign up, and you can connect more in Settings, under Models: Anthropic, OpenAI, OpenRouter, Gemini, xAI, or any server that works like OpenAI's, such as Ollama. Then pick a model for all your nanos, or one for each.

While you're setting up, **Try it** asks the model one short question, so you know that it answers. Your provider may charge a tiny amount for that.

Everyone connects their own. A key is only used for the work of the person it belongs to.

## A ChatGPT plan

With a Go, Plus, Pro or Business plan you don't need a key. Choose ChatGPT plan among the providers and sign in. This uses OpenAI's [sign-in for open-source apps](https://developers.openai.com/siwc/token-sharing-open-source), which is a preview.

OpenAI only sends you back to `127.0.0.1`. So if Nanocrew runs on another machine, your browser ends up at a page that can't load. Copy that page's address into Nanocrew to finish.

A sign-in is only ever used for its owner's nanos. To end it, remove it in Settings, under Models, or disconnect Nanocrew in ChatGPT's settings.

A paid or hosted service built on Nanocrew needs OpenAI's approval first.

## Ollama

Ollama on the same machine is at `http://host.docker.internal:11434/v1`, once it [listens on more than localhost](https://docs.ollama.com/faq). If you run Nanocrew [from source](development.md) without Docker Compose, it's at `http://localhost:11434/v1`.

Only the first account can connect a model server on Nanocrew's own network. Others need a public `https://` address.

## A model for the whole server

You can also put a key in [`.env`](configure.md):

```sh
ANTHROPIC_API_KEY=
```

The [AI docs](https://laravel.com/rust/docs/ai) list the other providers and their settings. With keys for several, also say which one to use, like `AI_PROVIDER=anthropic`. Until you do, the server has no model, and its log says so. A server without a key, such as Ollama, always needs `AI_PROVIDER`. Only the first account can use that model, unless you set `SHARE_SERVER_MODEL=true`. Then everyone on the install uses it at your cost.
