# Where usage reports go

A Cloudflare Worker at `nanocrew-telemetry.timb.dev`. It takes the [usage reports](../docs/telemetry.md#the-usage-report) of Nanocrew installs, refuses everything else, and passes them on to PostHog in the EU. It keeps nothing itself.

Only whoever owns that address needs this. If you run Nanocrew, you don't.

## Put it online

It needs the domain `timb.dev` at Cloudflare, without a DNS record for `nanocrew-telemetry` yet, and a PostHog project in the EU. Turn on "Discard client IP data" in the settings of that project as well.

```sh
cd telemetry
bunx wrangler@4 login
bunx wrangler@4 deploy
bunx wrangler@4 secret put POSTHOG_TOKEN
```

The last one asks for the project's token, which starts with `phc_`. Until it's there, the Worker answers 503 and installs try again an hour later.

Then see whether it's there. This answers 422, because it isn't a report:

```sh
curl --include --data '{}' https://nanocrew-telemetry.timb.dev/v1/reports
```

## In PostHog

One report becomes several events. All have the install's random number as their `distinct_id`, and its `version`:

- `install reported`, once a day for each install, with `computers`, `people`, `nanos`, `runs`, `requests`, `input_tokens` and `output_tokens`
- `model used`, for each model, with `provider`, `model`, `requests`, `input_tokens` and `output_tokens`
- `error counted`, for each kind of error, with `type`, `place` and `times`

So the number of installs is the unique users of `install reported`, and tokens for each model are the sum of `input_tokens` of `model used`, broken down by `model`.

Anyone can send a report that looks right, so treat the numbers as a good guess.

## Change it

What Nanocrew sends is made in `src/actions/telemetry.rs`. `tests/fixtures/usage-report.json` is what both sides are tested with. When a field changes, installs that weren't updated still send the old report, so go on taking both. Put the Worker online before the release that needs it.

```sh
bun run test:telemetry
```
