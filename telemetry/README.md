# Where usage reports go

A small server at `nanocrew-telemetry.timb.dev`. It takes the [usage reports](../docs/telemetry.md#the-usage-report) of Nanocrew installs, refuses everything else, and passes them on to PostHog in the EU. It keeps nothing itself, but Railway has a log of requests.

Only whoever owns that address needs this. If you run Nanocrew, you don't.

## Where it runs

On Railway, in the project `nanocrew-telemetry`. It deploys every change on `main` by itself. If you set it up again:

- The service comes from this repository, with `telemetry` as its root directory, and needs one variable: `POSTHOG_TOKEN`, the token of a PostHog project in the EU, which starts with `phc_`. Without it, the server answers 503 and installs try again an hour later.
- One instance is enough, and the limits only work with one, because it counts in memory.
- The DNS record at Cloudflare has to be **proxied**, the orange cloud. The server only knows from Cloudflare who's calling, and without that all installs share one limit. So don't give the service an address at `railway.app` either.
- Railway writes down the address of whoever calls and keeps it for 30 days, also behind Cloudflare. There's no way to turn that off, so `docs/telemetry.md` says so.

To see whether it's there, open <https://nanocrew-telemetry.timb.dev>. It leads to the guide about reports.

## In PostHog

One report becomes several events. All have the install's random number as their `distinct_id`, and its `version`:

- `install reported`, once a day for each install, with `computers`, `people`, `nanos`, `runs`, how many `apps` and `channels` are connected, `requests`, `input_tokens` and `output_tokens`
- `app connected`, for each app, with `app` and roughly how many `connections`
- `channel connected`, for each one, with `channel`
- `model used`, for each model, with `provider`, `model`, `requests`, `input_tokens` and `output_tokens`
- `error counted`, for each kind of error, with `type`, `place` and `times`

So the number of installs is the unique users of `install reported`, and tokens for each model are the sum of `input_tokens` of `model used`, broken down by `model`.

## What's made up

Nanocrew is open source, so nothing in a report can prove that it's real. The server makes faking one harder:

- It refuses more requests or tokens than an install could use in a day.
- A model that isn't on [models.dev](https://models.dev), or an app that isn't in `src/apps.json`, is `other`, so nobody can put words of their own there.
- There's no such list for errors. A `type` that isn't written like a Rust type is `other`, and a `place` that isn't written like a file of ours is `elsewhere`. What's in a type's angle brackets is left out. Someone can still make up a name of that shape.

To leave out most of the rest, count only installs that reported on at least three days. As an SQL insight in PostHog:

```sql
SELECT count() FROM (
    SELECT distinct_id FROM events
    WHERE event = 'install reported' AND timestamp > now() - INTERVAL 30 DAY
    GROUP BY distinct_id
    HAVING uniq(toDate(timestamp)) >= 3
)
```

Someone who really wants to can still send many over days, so treat the numbers as a good guess.

## Change it

What Nanocrew sends is made in `src/actions/telemetry.rs`. `tests/fixtures/usage-report.json` is what both sides are tested with. A new app in `src/services/apps.rs` goes into `src/apps.json` too, and a test compares them. When a field changes, installs that weren't updated still send the old report, so go on taking both. Have it online before the release that needs it.

```sh
bun run test:telemetry
```
