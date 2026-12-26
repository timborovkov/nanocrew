# Where usage reports go

A small server at `nanocrew-telemetry.timb.dev`. It takes the [usage reports](../docs/telemetry.md#the-usage-report) of Nanocrew installs, refuses everything else, and passes them on to PostHog in the EU. It keeps nothing itself.

Only whoever owns that address needs this. If you run Nanocrew, you don't.

## Where it runs

On Railway, in the project `nanocrew-telemetry`. It deploys every change on `main` by itself. If you set it up again:

- The service comes from this repository, with `telemetry` as its root directory, and needs one variable: `POSTHOG_TOKEN`, the token of a PostHog project in the EU, which starts with `phc_`. Without it, the server answers 503 and installs try again an hour later.
- One instance is enough, and the limits only work with one, because it counts in memory.
- The DNS record at Cloudflare has to be **proxied**, the orange cloud. Railway writes down the address of whoever calls, and that way it's only Cloudflare's. So don't give the service an address at `railway.app` either.
- In PostHog, turn on "Discard client IP data" in the settings of the project.

To see whether it's there, open <https://nanocrew-telemetry.timb.dev>. It leads to the guide about reports.

## In PostHog

One report becomes several events. All have the install's random number as their `distinct_id`, and its `version`:

- `install reported`, once a day for each install, with `computers`, `people`, `nanos`, `runs`, `requests`, `input_tokens` and `output_tokens`
- `model used`, for each model, with `provider`, `model`, `requests`, `input_tokens` and `output_tokens`
- `error counted`, for each kind of error, with `type`, `place` and `times`

So the number of installs is the unique users of `install reported`, and tokens for each model are the sum of `input_tokens` of `model used`, broken down by `model`.

Anyone can send a report that looks right, so treat the numbers as a good guess.

## Change it

What Nanocrew sends is made in `src/actions/telemetry.rs`. `tests/fixtures/usage-report.json` is what both sides are tested with. When a field changes, installs that weren't updated still send the old report, so go on taking both. Have it online before the release that needs it.

```sh
bun run test:telemetry
```
