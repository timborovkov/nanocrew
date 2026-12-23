# The Railway template

What the "Deploy on Railway" template contains. Railway keeps the template itself, so change it there too when something here changes.

## Settings

One service, named `Nanocrew`:

| Setting             | Value                                     |
| ------------------- | ----------------------------------------- |
| Source              | `https://github.com/timborovkov/nanocrew` |
| Volume              | mounted at `/app/storage`                 |
| Public networking   | HTTP, with a generated domain             |
| Health check path   | `/up`                                     |
| Replicas            | 1                                         |
| Serverless/sleeping | off, because nanos work in the background |
| Start command       | none, because the `Dockerfile` has it     |

Its variables:

| Variable                | Value                                   | Description to show                                                                                                                            |
| ----------------------- | --------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------- |
| `APP_URL`               | `https://${{RAILWAY_PUBLIC_DOMAIN}}`    | The address of your install.                                                                                                                   |
| `TRUSTED_PROXIES`       | `*`                                     | Only Railway's proxy can reach the app, so it's trusted.                                                                                       |
| `SIGN_UP_CODE`          | `${{secret(32)}}`                       | Made for you. Enter it when you create the first account.                                                                                      |
| `SANDBOX_IMAGE`         | `ghcr.io/timborovkov/nanocrew-computer` | What's installed on each nano's computer.                                                                                                      |
| `RAILWAY_SANDBOX_TOKEN` | empty and optional                      | Gives each nano a computer. Leave it empty for now. After the deploy, create a token in the project's Settings, under Tokens, and add it here. |

`RAILWAY_SANDBOX_TOKEN` can't be filled in before the deploy, because a project token belongs to a project that doesn't exist yet. Never save a real one in the template.

`APP_KEY` isn't in the list: the app makes its own and keeps it on the volume.

## Overview

Paste this when publishing:

```markdown
# Deploy and Host Nanocrew with Railway

Nanocrew gives you AI teammates, called nanos, on a server of your own. Each nano has a job, a memory, a conversation, and a computer it runs commands in. You choose the model it thinks with, and what it may do without asking you.

## About Hosting Nanocrew

Nanocrew is one service with a volume for its database and uploads. Each nano's computer is a Railway Sandbox of its own, which sleeps after 5 idle minutes. This needs the Hobby or Pro plan, because on others Railway deletes idle sandboxes, and the nano's files with them.

After the deploy:

1. Copy `SIGN_UP_CODE` from the service's variables, open its domain and sign up with it. The first account owns the install.
2. In the project's Settings, under Tokens, create a token for the production environment. Add it to the service as `RAILWAY_SANDBOX_TOKEN`, and deploy the change. Until then nanos can chat, but have no computer.
3. In Nanocrew's Settings, under Models, connect a model provider with your own key.

Keep the service at one replica. The token can change everything in its environment, so don't put other apps in this project.

## Common Use Cases

- Hand off work with files, such as spreadsheets, slides, charts and PDFs
- Write and run small scripts
- Keep a teammate for each job, which remembers what you told it

## Dependencies for Nanocrew Hosting

- An API key for a model provider, such as Anthropic, OpenAI or OpenRouter

### Deployment Dependencies

- [Nanocrew on GitHub](https://github.com/timborovkov/nanocrew)
- [Railway Sandboxes](https://docs.railway.com/sandboxes)

### Why Deploy Nanocrew on Railway?

Railway runs the app, its storage and every nano's computer in one project. Nanos' sandboxes are kept off the project's private network, and have no internet access unless you turn it on. Set `SANDBOX_NETWORK=bridge` and `SANDBOX_MEMORY=1g` to let them use their web browser.
```
