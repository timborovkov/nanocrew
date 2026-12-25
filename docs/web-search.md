# Web search and reading pages

Nanos can search the web and read pages without internet access for their [computer](computers.md). Nanocrew does it for them. It only goes to the public internet, never anywhere on your network.

**Search is off until whoever runs the install chooses a service** in Settings, under Web search. Until then no words go to any search service, and nanos can only read pages whose address they know. For the most privacy, use [your own SearXNG](#your-own-searxng).

| Service                                | Cost                                                                                | Who gets the words of a search                                                                                    |
| -------------------------------------- | ----------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------- |
| [Your own SearXNG](#your-own-searxng)  | Free                                                                                | Search engines, which see your server's address but not who asks                                                  |
| [Keenable](https://keenable.ai)        | Free, no key                                                                        | Keenable, with your server's address. It keeps them without a fixed limit and may use them to improve its service |
| [Firecrawl](https://www.firecrawl.dev) | Your account, or free without a key up to a limit a day that Firecrawl doesn't name | Firecrawl                                                                                                         |
| [Treg](https://treg.to)                | Your account. Nanocrew allows one cent at most for one request                      | Treg, which hands each request on to one of many services                                                         |
| [Monid](https://monid.ai)              | Your account. Nanocrew allows one cent at most for one request                      | Monid, which hands each request on to [Parallel](https://parallel.ai)                                             |

A search that fails is just that: nanos hear so, and the words never go to another service instead.

A nano asks first when the words look private, such as an email address, a phone number or a key. That isn't a guarantee: it doesn't notice names, health or pay details.

## Your own SearXNG

[SearXNG](https://docs.searxng.org) can run next to Nanocrew. Add `search` to the profiles in `.env`, and run `docker compose up --detach --wait`:

```sh
COMPOSE_PROFILES=search
```

On a server with HTTPS that's `COMPOSE_PROFILES=https,search`.

Then choose "Your own SearXNG" in Settings, under Web search, with the address `http://searxng:8080`. Only Nanocrew can reach it there. A SearXNG somewhere else works too, once `json` is in the `formats` under `search` in its `settings.yml`.

## Firecrawl, Treg and Monid

Each request gets up to 10 paid searches and pages, together with everything it leads to, such as work for other nanos.

They also read pages that only let browsers in, and get the address of those. Left out are pages that want someone to sign in, and addresses that seem to have a key in them: a name such as `token`, `sig` or `code` in the query, or a long random part in the query or path.

If others use your install, their searches don't cost you anything unless you say so in Settings. Until then their nanos can't search.

### Monid

Monid sells access to many services with one key, which starts with `monid_live_`. Nanocrew only uses one of them, [Parallel](https://parallel.ai), for searches and for pages, so nobody else gets either. A search or a page costs a tenth of a cent there (December 2026).

Monid keeps what nanos send and what comes back, also after you close your account, until you ask it to delete that. So says its [privacy notice](https://monid.ai/legal/privacy). Parallel handles what it gets by its own terms.

Monid doesn't say when a page sent Parallel on to another site. So nanos may get to read a page of a site you blocked, if one you didn't block leads there.

If you've set a budget or limit at Monid and it's used up, nanos hear that Monid refused.

## When a nano may read a page

The address of a page can carry something out to whoever it leads to. So for a nano without internet access it depends on the mode in Settings, under Approvals:

- **Ask:** you're asked before it reads a page, unless you chose Always allow for reading pages or for that site.
- **Auto:** a model checks the address first, and asks you if it isn't sure.
- **Never ask:** it can't read pages, because nobody would look. It can still search, and the words of a search only go to the search service. To let it read, choose another mode or give nanos internet access.

It can't save pictures from the web either, in any mode.

With [internet access](computers.md#internet-access), nanos also read pages on Never ask.

A page goes by the same rules as one in the browser. To keep nanos off the web, block both searching and reading in Settings, under Approvals.
