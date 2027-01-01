# Web search and reading pages

Nanos search the web and read the pages they find right away, without a key and without internet access for their [computer](computers.md). Nanocrew does it for them. It only goes to the public internet, never anywhere on your network.

Whoever runs the install chooses the service in Settings, under Web search, or turns it off there. Until then it's the built-in search.

| Service                                     | Cost                                                                                | Who gets the words of a search                                                                                    |
| ------------------------------------------- | ----------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------- |
| [The built-in search](#the-built-in-search) | Free, no key. This is where you start                                               | Google and DuckDuckGo, which see your server's address but not who asks                                           |
| [Your own SearXNG](#your-own-searxng)       | Free                                                                                | Search engines, which see your server's address but not who asks                                                  |
| [Keenable](https://keenable.ai)             | Free, no key                                                                        | Keenable, with your server's address. It keeps them without a fixed limit and may use them to improve its service |
| [Firecrawl](https://www.firecrawl.dev)      | Your account, or free without a key up to a limit a day that Firecrawl doesn't name | Firecrawl                                                                                                         |
| [Treg](https://treg.to)                     | Your account. Nanocrew allows one cent at most for one request                      | Treg, which hands each request on to one of many services                                                         |
| [Monid](https://monid.ai)                   | Your account. Nanocrew allows one cent at most for one request                      | Monid, which hands each request on to [Parallel](https://parallel.ai)                                             |

A search that fails is just that: nanos hear so, and the words never go to another service instead.

A nano asks first when the words look private, such as an email address, a phone number or a key. That isn't a guarantee: it doesn't notice names, health or pay details.

## The built-in search

Nanocrew's image has [SearXNG](https://docs.searxng.org) in it, which asks Google. Only when Google finds nothing or doesn't answer does it ask DuckDuckGo too. It runs on your server, keeps no searches, and tells them nothing about you or your nanos. Whoever is asked does get the words, and your server's address.

- It starts with a search, and stops after 15 minutes without one. While it runs, it takes about 100 MB of memory. The first search after Nanocrew starts takes a few seconds longer, and one that wakes it again about a second.
- **Search engines refuse servers that search a lot,** for minutes or for an hour. At a cloud provider that can happen after a few dozen searches, because others there use the same addresses. DuckDuckGo wants a CAPTCHA after a few searches in a row, so Nanocrew leaves five seconds between those. When only one of them looked and found nothing, nanos hear that too. When neither answers, they hear that the search failed, and Nanocrew's log says why. If that happens often, choose another service.
- It's updated with Nanocrew, because search engines change.
- Only Nanocrew can reach it. It runs as a user of its own, which can't read your database or keys.

SearXNG is a program of its own under the [AGPL](https://github.com/searxng/searxng/blob/master/LICENSE), which Nanocrew ships unchanged but for its settings. Its licence and the address of its source are in `/opt/searxng` in the image.

If you run Nanocrew without its image, there's no built-in search, and search is off until you choose a service.

## Your own SearXNG

You only need this if you want other search engines or settings than the built-in search has.

SearXNG can also run next to Nanocrew, in a container of its own. Add `search` to the profiles in `.env`, and run `docker compose up --detach --wait`:

```sh
COMPOSE_PROFILES=search
```

On a server with HTTPS that's `COMPOSE_PROFILES=https,search`.

Then choose "Your own SearXNG" in Settings, under Web search, with the address `http://searxng:8080`. Only Nanocrew can reach it there. A SearXNG somewhere else works too, once `json` is in the `formats` under `search` in its `settings.yml`.

## Firecrawl, Treg and Monid

Each request gets up to 10 paid searches and pages, together with everything it leads to, such as work for other nanos.

They also read pages that only let browsers in, and get the address of those. Left out are pages that want someone to sign in, and addresses that seem to have a key in them: a name such as `token`, `sig` or `code` in the query, or a long random part in the query or path.

If others use your install, their searches don't cost you anything unless you say so in Settings. Until then they go to the built-in search.

### Monid

Monid sells access to many services with one key, which starts with `monid_live_`. Nanocrew only uses one of them, [Parallel](https://parallel.ai), for searches and for pages, so nobody else gets either. A search or a page costs a tenth of a cent there (December 2026).

Monid keeps what nanos send and what comes back, also after you close your account, until you ask it to delete that. So says its [privacy notice](https://monid.ai/legal/privacy). Parallel handles what it gets by its own terms.

Monid doesn't say when a page sent Parallel on to another site. So nanos may get to read a page of a site you blocked, if one you didn't block leads there.

If you've set a budget or limit at Monid and it's used up, nanos hear that Monid refused.

## How a page is read

Nanocrew reads pages as itself and never pretends to be a person's browser. So some sites turn it away. Nanos then hear that, and go on with another page instead of trying again. To still read as much as it can, Nanocrew:

- **Asks for Markdown.** Many sites with documentation have every page in it, without menus.
- **Uses a site's own API or feed** where it's open to everyone: npm, PyPI, crates.io, Stack Overflow and the other Stack Exchange sites, and Medium. Stack Exchange answers about 150 questions a day for one server. Files on GitHub come as plain text.
- **Looks at `llms.txt`,** where a site lists its pages for programs, when a page is missing or can't be read.

### PDFs

Nanos read PDFs of up to 20 MB, five pages at a time. They get the text, and pictures of the pages for a model that can see. So charts, drawings and scanned pages count too. A model that can't see goes by the text alone, and so does one on a server of your own, because Nanocrew can't tell what it does with pictures. The pictures are only sent while the nano works on that message, and are never saved. Each costs about as much as a page of text or two, depending on the model.

Nanocrew reads PDFs itself, so no other service gets them, only your model.

### Pictures

Give a nano the address of a picture, such as a chart or a diagram, and it can look at it: PNG, JPEG, WebP and GIF files of up to 10 MB and 24 megapixels. Of an animation it sees the first frame. This also needs a model that can see, and what's true for the pictures of a PDF's pages is true here: Nanocrew gets them itself, only your model sees them, and they're never saved.

### Long pages and scripts

Nanos can look for words in a long page, instead of reading all of it. What a page only shows with scripts, they need [their browser](computers.md#a-web-browser) for.

If you chose Firecrawl, Treg or Monid, that service reads what's still left. Without one of them, nothing goes to anyone but the site.

## When a nano may read a page

The address of a page can carry something out to whoever it leads to. So for a nano without internet access it depends on the mode in Settings, under Approvals:

- **Ask:** you're asked before it reads a page, unless you chose Always allow for reading pages or for that site.
- **Auto:** a model checks the address first, and asks you if it isn't sure.
- **Never ask:** it can't read pages, because nobody would look. It can still search, and the words of a search only go to the search service. To let it read, choose another mode or give nanos internet access.

It can't save pictures from the web either, in any mode.

With [internet access](computers.md#internet-access), nanos also read pages on Never ask.

A page goes by the same rules as one in the browser. To keep nanos off the web, block both searching and reading in Settings, under Approvals.
