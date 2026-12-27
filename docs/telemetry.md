# What Nanocrew reports

Three things can leave your install so that someone sees how Nanocrew does. Only the first is on by itself, and each is a setting [in `.env`](configure.md):

|               | Who gets it                            | Without a setting | What's in it                                           |
| ------------- | -------------------------------------- | ----------------- | ------------------------------------------------------ |
| Usage report  | The people who make Nanocrew           | on                | Counts, and names of public models and apps            |
| Error reports | Your own Sentry account                | off               | What kind of error, and where in the code              |
| AI traces     | A service you choose, such as Langfuse | off               | **Everything people and nanos write, and the answers** |

Everyone on an install sees in Settings, under Privacy, which of them are on and where they go. Whoever runs it sees the usage report itself there too.

The same page says whether [HTML that nanos make](security.md#html-that-nanos-make) may load libraries and fonts from other sites, and has the switch for that.

## The usage report

It says which models and apps people use, how much, and what goes wrong, so we know what to work on. To turn it off, put this in `.env` and [start Nanocrew again](configure.md):

```sh
TELEMETRY=off
```

`DO_NOT_TRACK=1` does the same.

Nothing is sent before whoever runs the install has seen a notice about it, and the first report comes on the second day after that at the earliest. From then on there's one a day, about the day before in UTC. If it doesn't get through that day, nobody hears about it later.

This is all of it:

| Field       | What it says                                                                                                                      |
| ----------- | --------------------------------------------------------------------------------------------------------------------------------- |
| `install`   | A random number, so that one install counts once. It's made only for this, and isn't worked out from anything about you           |
| `day`       | The day it's about                                                                                                                |
| `version`   | The version of Nanocrew                                                                                                           |
| `computers` | Where nanos' computers run: `local`, `railway`, `e2b` or `daytona`                                                                |
| `people`    | Roughly how many accounts there are: `0`, `1`, `2-5`, `6-20`, `21-100`, `101-500` or `501+`                                       |
| `nanos`     | Roughly how many nanos, without archived ones                                                                                     |
| `runs`      | Roughly how many times a nano started to work that day                                                                            |
| `apps`      | Which apps are connected, and roughly how often each                                                                              |
| `channels`  | Where people reach their nanos: `telegram`, `mail`, `slack`, `whatsapp`, `teams`, `lark` or `sms`                                 |
| `models`    | For each model its provider, how many requests it got, and how many tokens went in and came out                                   |
| `errors`    | For each kind of error since the last report its type, the file and line of our code, and how often it came up. Never its message |

A model has its name in there only if it's on the public list of [models.dev](https://models.dev). Any other is `other`, because a name can be your own. With `MODEL_LIST_URL=off`, all of them are `other`.

In the same way, an app has its name in there only if it's one that Nanocrew offers under Settings. Those you connect with Composio are together as `composio`, and any other is `other`, without its name or address.

There are no names, email addresses, chats, files or keys in it, and nothing about which nano or person used what.

It goes to `nanocrew-telemetry.timb.dev`. What runs there is [in this repository](../telemetry): it checks the report, refuses everything that isn't one, and passes it on to [PostHog](https://posthog.com) in the EU. Any request on the internet shows the address it comes from. We only use that to limit how many reports come from one place in a minute. It isn't in the report, and PostHog never gets it. But the server runs on [Railway](https://railway.com), with Cloudflare in front, and both see it. Railway keeps it in its log of requests for up to 30 days, which we can't turn off. That log doesn't have what's in the report.

If you work on Nanocrew with `APP_ENV=local`, nothing is sent. `TELEMETRY_URL` sends the reports to a server of your own instead.

## Error reports

To see errors of your install in [Sentry](https://sentry.io), make a project there and set its DSN:

```sh
SENTRY_DSN=https://…@….ingest.de.sentry.io/…
```

A service that understands Sentry's format works too, such as [GlitchTip](https://glitchtip.com). `SENTRY_ENVIRONMENT` names this install, if several share a project.

Sentry gets the kind of error, the way through the code that led to it, and the version. An error's message is only there if Nanocrew wrote it itself, with keys left out as far as they can be recognised, because the others can quote what someone wrote. It isn't told who it happened to, what they asked for or what your server is called. Like any service, it sees the address your server sends from. Such a message can still name something of yours, such as an app you connected.

The same error goes there at most once in ten minutes. A model that doesn't answer isn't sent, nor is a key that doesn't work or an empty account, because nanos handle that themselves. Only a request that a provider turned down is, because that can be a mistake in Nanocrew. The log always has all of them. Errors in people's browsers aren't sent.

## AI traces

Traces show what each model was asked, what it answered, how long that took and how many tokens it was. They help you see why a nano did something.

**They contain what everyone on the install writes to their nanos, and what nanos read and answer.** Whoever can open the service can read all of it. So tell the people you share the install with. Nanocrew says so in their settings too.

It works with any service that takes OpenTelemetry over HTTP. For [Langfuse](https://langfuse.com), which is free to start with and which you can run yourself, make a project, and take its secret key and its ID:

```sh
OTEL_EXPORTER_OTLP_ENDPOINT=https://cloud.langfuse.com/api/public/otel
OTEL_EXPORTER_OTLP_HEADERS="Authorization=Bearer sk-lf-…,langfuse-project-id=…,x-langfuse-ingestion-version=4"
```

That address is for Langfuse in the EU. In the US it's `https://us.cloud.langfuse.com/api/public/otel`, and your own has yours at the start, like `https://langfuse.example.com/api/public/otel`. Your own needs version 3.22 or newer.

The secret key and the project's ID are both in Langfuse, in the project's settings. If Nanocrew runs on Railway, put the two under Variables of its service there, without the quotes.

Each request to a model becomes one entry, and all that belong to one piece of work are together. A nano's name is the name of the trace, and its conversation the session.

What looks like a key or a password is left out, but Nanocrew can't recognise every one. Pictures, files, the model's thinking, phone calls, dictation and what's read aloud are left out too, and very long texts are cut. If the service doesn't answer, Nanocrew tries once more and then lets that entry go. Nanos never wait for it.

`OTEL_EXPORTER_OTLP_TRACES_ENDPOINT` and `OTEL_EXPORTER_OTLP_TRACES_HEADERS` win over the two above, and the address in the first is used exactly as it is. `OTEL_SERVICE_NAME` changes the name `nanocrew`. `OTEL_SDK_DISABLED=true` turns traces off.
