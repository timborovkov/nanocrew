# Where usage reports go

A Cloudflare Worker at `nanocrew-telemetry.timb.dev`. It takes the [usage reports](../docs/telemetry.md#the-usage-report) of Nanocrew installs, refuses everything else, and passes them on to PostHog in the EU. It keeps nothing itself.

Only whoever owns that address needs this. If you run Nanocrew, you don't.

## Put it online

You do this once, in the browser. `timb.dev` has to be in the same Cloudflare account, without a DNS record for `nanocrew-telemetry` yet.

1. In [PostHog](https://eu.posthog.com), make a project in the EU. Turn on "Discard client IP data" in its settings, and copy its project token, which starts with `phc_`.
2. In [Cloudflare](https://dash.cloudflare.com), under Workers & Pages, create one from a GitHub repository and pick this one. Name it `nanocrew-telemetry`, and set the root directory to `telemetry`.
3. In its settings, under Variables and Secrets, add a secret called `POSTHOG_TOKEN` with that token.

Cloudflare makes the address from `wrangler.jsonc`, and puts every change on `main` online by itself. Without the secret, the Worker answers 503 and installs try again an hour later.

To see whether it's there, open <https://nanocrew-telemetry.timb.dev>. It leads to the guide about reports.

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
