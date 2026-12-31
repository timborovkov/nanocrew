---
paths:
    - 'src/actions/{web_pages,web_files,web_search,apis,app_offers,managed_apps,connections,connection_names,sign_ins,registered_apps,unread_tools,tool_places,github_access}.rs'
    - 'src/services/{addresses,public_web,site_sources,pdf,page_text,composio,registrars,registry,apps}.rs'
    - 'src/services/{api,mcp,search}/**'
    - 'src/ai/{connections,tool_catalog,page_pictures}.rs'
    - 'src/ai/tools/{web,apps}.rs'
    - 'src/models/{mcp_server,mcp_tool,registered_app,composio_setting,search_setting}.rs'
    - 'src/http/handlers/{apis,connection*,managed_apps,registered_apps,search_settings}.rs'
    - 'docker/search/**'
    - 'resources/js/components/connections/**'
---

# The web, and other services

## The web and other people's servers

- Requests to an address someone typed in must carry `Address::guard` or use the client from `Address::transport`, so they stay where that person may go. An address a server points to goes through `Address::follow` first.
- What a nano gets from the web without its browser goes through `services::public_web`, which never leaves the public internet and asks the rules again about every redirect.
- Nanocrew never pretends to be a person's browser to get at a page. Where a site turns programs away, use its own way in for them (`services::site_sources`), or have the nano go on elsewhere. Every other address that `actions::web_pages` tries goes by the rules like the page itself, and none is tried when the page's own may let someone in (`lets_someone_in`).
- What a nano hears about a file it can't read (`actions::web_files`) is in our own words, and what the site calls it only picks one of the kinds we know. It names only tools that this nano has and may use (`Means`). When `fetch_page` learns to read a new kind of file, or a nano gets a tool for one, change the answer too.
- A PDF from outside is only ever taken apart by `services::pdf`, in a process of its own with limits and without our settings. What `serve` does there must need nothing but the file. Pictures of its pages go through `PagePictures`, which marks them as a stranger's, keeps them in the same place in every step and never saves them.
- A picture from the web is only shown to a model once `pictures::redraw` drew it anew, and through `PagePictures` too. The result has to hold the name that `show_one` returns, or for pages of a PDF their address, or the pictures never get to the model. It turns down tiny ones, because a provider that refuses one makes its model count as blind for a day.
- The only address of someone's own network that a search may reach is the one its install's owner saved (`actions::web_search`). A search goes to one service, once: when it fails the nano hears so, and no other service gets the words. Until whoever runs the install chooses a service, it's the SearXNG in Nanocrew's image (`services::search::built_in`), and off without that image. Never make one that sends the words to a single company the default. That SearXNG reads what strangers wrote, so it runs as a user of its own without Nanocrew's settings, and `docker/search/settings.yml` turns off its plugins, because one downloads lists at every start. Nothing about the install or who uses it goes along. It asks Google first, and DuckDuckGo only when that brings nothing, five seconds apart: asked every time, DuckDuckGo wants a CAPTCHA just when it's needed. A search failed only when neither answered. When only one looked and found nothing, that's the result, with a note that says who was missing.
- Whatever costs money is counted before it is asked for (`web_search::pay`), for all of a `chain` together, never tried twice, and only for whoever pays unless they share it (`web_search::current_for`).
- A nano without a network never sends an address it chose where nobody looks: it has no `save_picture`, and on Never ask `Standing::decide` holds `fetch_page` back.
- An OpenAPI description is a stranger's file. `services::api::document` stops while it reads one with too much in it, and counts what's looked at afterwards: go through it with `Document::resolve` and `looks_at`, never with a loop of your own. `actions::apis` reads one at a time for the whole server, and a run never waits for that.
- An app in `services::apps` has its address from the service's own documentation, and answered there. What `services::registry` finds is a stranger's: it's only asked when someone searches, shows as not checked, and never gets into the list.
- `ai::tool_catalog` only sends the connected tools a nano looked up when there are many, and those of ours that most chats never need. Never put them behind one tool that calls them by name: rules, cards and versions go by each tool's own. What `find_tools` returns keeps connected ones apart from ours, because their words are a stranger's.
- A nano only offers an app from that list (`offer_app`), at its own address or through Composio, as a card with nothing in it but our own words and the address (`app_offers::Offer`). While Composio is on, the card goes through there and also offers the direct way. An app that's connected both ways is used directly (`managed_apps::connected_twice`). For an app that isn't in the list, the card only leads to Composio's apps. What a nano calls it never gets on the card or to Composio, or it could send something out that way. Connecting it is for its owner alone, in Settings: in a shared space, the others only read whose turn it is.

## Connected tools

- Tools from connected servers are named `slug__tool`. Never name one of ours with two underscores in a row.
- What a connected server says is outside content: `ai::connections` marks it for the model, and nothing logs it. Its secrets only leave through `sign_ins::credential`.
- Files in an answer go to the nano's computer (`mcp::SentFile`, `Line::keep`), each in a new folder, so none replaces another. Their names go through `safe_name`. If one can't be saved, the answer says why and the call still counts as done, because the server already did it. Only an answer over `MAX_RESPONSE_BYTES` fails as a whole. The step in the chat shows each file's path or problem (`sentFiles` in `tools.ts`).
- A tool of ours for a connected app, such as Gmail's attachments (`mcp::gmail`), is added to its connection's `Session`. So it's a `McpTool` with its own rule, asks while it's new, and counts as outside content. Never make it a tool of its own beside the connection. The sign-in only goes to the same company's API, and only from the app's address in our list.
- An app someone registered at a company is a `RegisteredApp`, and only that keeps its secret: a sign-in has its ID, and `registered_apps::with_secret` adds the secret when it's needed. It's only for the addresses and the sign-in of its `Registrar`, because a stranger's server can send people to a company's sign-in too.
- Composio's key is the whole install's, in `ComposioSetting`. It only goes to Composio (`Composio::may_get_key`), for people who may use it, and nobody can choose the sign-in `managed` for an address they type. Whether someone signed in is what Composio says when asked, never the address they come back with.
- A connected tool goes through `Standing::decide` like any other, by its own rule in `mcp_tools`, which belongs to one server's tool at one `fingerprint`. A tool that's new or changed asks in every mode, and so does one set to ask. A block or an ask in `approval_rules` wins over it, and nothing allows one by its name alone. What a server says about a tool, such as that it only reads, changes nothing.
- For an app that costs its owner money (`apps::is_costly`), every tool asks in every mode until they always allow it, except the ones known to be free, because a new or renamed one could spend too.
- A run keeps to the connected tools the model was told about when it started (`Gate::tell_about`), and an owner's yes to the version they were asked about (`Reviewed::version`).
- A tool's name and description are a stranger's words, so one its owner hasn't looked at as it is now brings in outside content (`unread_tools`). Looking at it ends that, also for chats that already had it. Until then a run that could see such a run gets a copy of its mark, never `outside`, which would stay. Answers and errors always count.
- So the connection's page must show everything a nano is told about such a tool, with hidden characters spelled out.
- We only tell a server that it may ask its user something with each call, and only one without a handshake (`mcp::ask`). An older one would ask in the middle of a call, and that can't wait for someone or outlast a restart. What happens with a question is in [Approvals](approvals.md#what-a-server-asks).
- An API that an OpenAPI description tells about is a `McpServer` of the kind `api`, and each operation is a `McpTool`, so every rule for connected tools holds for it.
- Where an app's MCP server takes no key, the key goes to the service's own API (`KeyApi` in `services::apps`), with tools from a description in `services/api/own`. Keep those short, and take every path and input from the service's own description. They're read again after an update like any other.
- An API's key only goes to the address its owner confirmed, never to where the description is or to what that says later. `services::api::Operation` builds the request and never leaves that address. What decides where an input goes is part of the tool's fingerprint.
- A tool's name can say something else than what it does, so wherever someone reads about a call it also has the request itself (`Operation::shown`).
- A description can be anything, and many operations can share one huge part of it. So whatever `services::api::description` reads for each has a limit, and only one is read at a time for each person.
- Known limit: a chat reply from a connected server has no size limit, only the 30 minutes a run may work (`MAX_TIME`).
