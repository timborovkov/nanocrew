# Connect other services

In Settings, under Apps, pick an app and sign in. Your nanos can then use it. Choose which nanos may, and when they ask you first.

Some services ask you something themselves before they do what a nano wants. Google does that before Gmail sends a mail to someone else. You get [that question as a card](#when-a-service-asks-you).

Your sign-in is yours. Nobody else can use it or see it, also not in a shared space. But everyone in the space reads what a nano writes there from what it found.

The Timeline isn't among them, because your nanos also report there. It has a page of its own, [Work history](work-history.md).

## Composio, for most apps

This is optional, and off until whoever runs the server turns it on. [Composio](https://composio.dev) is a company that has sign-ins for hundreds of apps, so nobody has to register one. It's the quickest way to connect most of them, so it's on top of the page. With it, Google, Microsoft, Slack, HubSpot and Asana also only take a click and a sign-in.

1. In Settings, under Apps, press **Browse apps**.
2. Pick an app. You can search, or look through one category. All of Composio's list comes at once, so what you search for stays on your server.
3. Sign in with your account for that app. After that, your nanos can use it.

It's not private like the rest. Composio is in between:

- It keeps the sign-in to the app. Nanocrew never gets it.
- It sees everything your nanos send to the app and get from it, and may keep that for up to a year.
- It learns the address of your server. Nanocrew doesn't tell it who you are, but the app's sign-in may.

To turn it on, make an account there and open [your project's API keys](https://dashboard.composio.dev/~/project/settings/api-keys). If you land on Composio Connect, switch to Platform and open Settings, then API Keys. Copy the key that starts with `ak_`. The one under Connect starts with `ck_`, is only for your own apps and doesn't work here. Then, in Nanocrew's Settings, under Apps, press **Set up Composio** and enter it. The project's key is stored encrypted and never shown again. Choose there whether others on the server may use it too. They sign in with their own accounts, and what they use counts towards your plan at Composio.

Your nanos know whether it's on. If a task needs an app, or you ask for one through Composio, you get a card in the chat. While it's on, the card leads to Composio, and for an app that Nanocrew can also connect itself, it has a second button for that. An app that's connected both ways is used directly.

The apps you connected at Composio itself, or in another program, don't show up in Nanocrew. Each connection here has a sign-in of its own, so connect the app here once.

If you remove a connection, or turn all of it off, Nanocrew tells Composio to end the sign-in at the app and forget it.

## Several accounts of one app

You can connect the same app more than once, such as Sentry for work and for yourself. Pick it again under Apps, where it says “Add another account”. Each has a sign-in of its own and its own choice of nanos. Give each a name that tells them apart: your nanos go by it too.

If the app signs you in to the same account again, sign out on its page first, and then connect it.

## Files from your apps

When an app sends a nano a picture, a PDF or another file, it's saved on the nano's computer, in `apps`, and the nano can work with it there. That also goes for a file that the app only sends a link to. An answer can bring up to 10 files. More than that are left out, and the nano hears so. From most apps they can have about 5 MB together, and less if the app sends each one twice. If they have more, the nano gets an error and none of them.

**From mails in Gmail,** a nano can get attachments of up to 25 MB each. Google's own server for Gmail only tells it their names, so Nanocrew adds a tool of its own to the connection, `save_attachment`. It uses the sign-in you already have, and follows your choice of nanos and your rules like Gmail's other tools. It's new, so your nanos ask you until you've looked at it on Gmail's page in Settings, under Apps.

In a shared space, everyone who can use the nano can also open what's on its computer. That includes files that came from your account. Before you connect a private mailbox there, think of what's attached in it, and choose which nanos may use it.

Gmail through [Composio](#composio-for-most-apps) doesn't get that tool.

**From Outlook and OneDrive,** a nano can get attachments and files of up to 25 MB each, and it can put files of that size from its computer into OneDrive. This doesn't work through Composio in the same way: there, what the table below says counts.

**To sort mail in Gmail,** such as adding labels or moving it to the trash, a nano needs a permission that older sign-ins don't have. If you connected Gmail before, sign in to it again.

What works for which kind of connection:

| The app sends the file                            | Directly, or with an MCP server's address | Through Composio | An API with an OpenAPI description |
| ------------------------------------------------- | ----------------------------------------- | ---------------- | ---------------------------------- |
| Inside its answer                                 | Yes, about 5 MB together                  | Yes, the same    | No                                 |
| As a link to download it                          | Yes, up to 25 MB                          | Yes, the same    | Yes, up to 25 MB                   |
| As the whole answer, such as a PDF                | Doesn't happen                            | Doesn't happen   | Yes, up to 25 MB                   |
| As Base64 text somewhere in data of the app's own | No, except from Google Drive              | No               | No                                 |

**When an app sends a link,** Nanocrew downloads the file, so it also works while the nano's computer has no internet access. The nano does that with a tool of its own, `save_linked_file`:

- It only takes an address that an app sent in the same chat, exactly as it was there. If a nano wrote the address into an app before, in any chat, it isn't used. So a nano can't make one up to send something out.
- Your sign-in or key for the app never goes along. A link that needs one doesn't work.
- It only goes to the public internet over https, also when the link leads on to another place. So a link into your own network doesn't work.
- Your rules for the site count, as for [any other page](security.md#when-nanos-ask-you). On Ask, you're asked first. **Always allow** then goes for all links that your apps send, because many apps share the same storage.
- Many links only work for an hour or less. If one ran out, the nano asks the app for a new one.

**When an API answers with a file,** it's saved under the name the API gives it. If your key for the API is in the file, Nanocrew doesn't save it, and the nano hears why. It can't find a key in something compressed, such as a .zip.

## With an API key

Many apps also take a key or token that you make on one page and paste. Pick the app under Apps. HubSpot, Slack and Asana ask for a key right away, and the page shows each step. For the others, choose “Use an API key instead”:

Airtable, Atlassian, Cloudflare, Context7, DigitalOcean, Firecrawl, GitLab, Hugging Face, Linear, Neon, Netlify, Notion, PlanetScale, PostHog, Sentry, Stripe, Supabase and Treg.

- **What a key may do is up to you.** Most services let you choose that when you make it. Give it only what your nanos need.
- **HubSpot and Asana** don't take a key at the server their sign-in uses. With one, your nanos use their usual API instead, with fewer tools: contacts, companies, deals, tickets, notes and tasks at HubSpot, and tasks, projects and comments at Asana. HubSpot may not let a key write notes and tasks. If you need more, [register an app](#a-one-time-set-up) and sign in.
- **Slack** still needs an app of your own, but one click fills everything in, and you copy one token instead of a client ID and secret.
- **Google Calendar, Gmail, Google Drive, Outlook, Outlook Calendar and OneDrive** have no keys for this. They need the set-up below, at [Google](#google) or [Microsoft](#microsoft), or [Composio](#composio-for-most-apps).

Nanocrew tries a key before it saves it, except at Context7. When a key ends, enter a new one with **Replace token** or **Replace value** on the app's page, which also links to where you get it.

### When a key or sign-in ends

- **A key with an end:** if the service gives your key one, enter that day when you connect the app. You get a [notification](notifications.md) a week before. The day only reminds you: the key works for as long as the service takes it.
- **A sign-in** is renewed by itself, also when no nano uses it for a while. Some services end it all the same, for example when you change your password there.
- **When an app no longer lets Nanocrew in,** you hear about it once. Your nanos can't use it until you replace the key or sign in again, and your routines stay on but may fail. A dot on your account leads to it.
- **When an app keeps turning a key down without saying why,** for example with "Status 403" or "Invalid token" from its tools, you hear about it after three times in a row. After ten in a row over at least a day, your nanos stop using it too. One tool that works starts the count over.

## A one-time set-up

Google Calendar, Gmail, Google Drive, Outlook, Outlook Calendar, OneDrive, Slack, HubSpot and Asana only let people sign in through apps that someone registered with them. All but Google's and Microsoft's also work [with a key](#with-an-api-key). To sign in, Nanocrew needs an app of your own there. You register it once, and then it's a click and a sign-in like everywhere else. One app at Google works for Calendar, Gmail and Drive, and one at Microsoft for Outlook, its calendar and OneDrive.

Pick the app under Apps. The page shows each step, with links to the right places and the address to copy.

- **For everyone:** whoever runs the server can register an app for everyone on it. The others then only sign in, with their own accounts.
- **Only for you:** if there's no app for everyone, you can register one that only you use.

The secret of an app is stored encrypted and never shown again. Your apps are at the bottom of the page. If you enter a new secret there, everything goes on. If you remove an app or enter another one, everyone who signed in with it has to do so again.

### Google

If you connect one Google account, make a _personal_ app. It takes a minute, doesn't expire, and Google shows no warnings. Only the account that made it can sign in.

For more accounts, you need a normal app, which takes about ten minutes:

- Choose _Internal_ if everyone has an account in your Google Workspace. Then you're done after a few steps.
- Otherwise choose _External_, and publish it. While Google calls it _Testing_, every sign-in ends after 7 days.
- Google warns that it hasn't verified the app. That's expected, and people can go on. Up to 100 people can sign in to an app that isn't verified.

Google only sends people back to a domain with https, or to `localhost`.

### Microsoft

This is for Outlook, Outlook Calendar and OneDrive, with private accounts such as those at Outlook.com and Hotmail, and with accounts from work or school. It costs nothing.

- **Who can register it:** someone with an account from work usually can, unless their company turned that off. With only a private account, you first need to [sign up for Azure](https://azure.microsoft.com/free), and Microsoft asks for a payment card there.
- **Pick the account type “Any Entra ID Tenant + Personal Microsoft accounts”,** also if everyone is in one company. Apps for a single company don't work here.
- **At work, an admin may have to approve it.** Many companies don't let people give an app their mail themselves. An admin does it once for everyone, on the app's page at Microsoft under “API permissions”, with “Grant admin consent”. Without it, Microsoft says “Need admin approval” when someone signs in.
- **The secret ends,** after two years at the latest. You pick when as you make it. Then make a new one and enter it at the bottom of the page under Apps, and everything goes on. If the old one ended before that, this also brings back the connections that stopped because of it.

Microsoft only sends people back to an address with https, or to `localhost`.

What nanos can do:

- **Outlook:** search, read, sort and flag mail, move it to other folders, save attachments, and write drafts. They can also send, reply and forward. They can't attach files to a mail yet.
- **Outlook Calendar:** look up, add, change and delete events, and answer invitations. If an event has attendees, Microsoft writes to them each time. Nanos can't see when other people are free.
- **OneDrive:** find files and folders, save them on their computer, add, move, rename and delete them, and share them. What's in SharePoint or Teams, or what others shared with you, isn't there.

**Sending, replying, forwarding and sharing ask you every time,** in every mode, until you set that tool to “Always allow”. For the calendar, your usual rules count, also for invitations. If you want to see those first, set its tools to “Ask” on its page.

To take the access back at Microsoft too, remove the app there: [with a private account](https://account.live.com/consent/Manage), or [with one from work](https://myapps.microsoft.com). Microsoft has no way for Nanocrew to do that when you remove a connection.

### Slack

The app works for people in the workspace you make it in. An admin may have to approve it.

## Something with a token

GitHub, Render and Google Maps only work with a token or key. The page links to where you make one. Give it access to only what your nanos need.

### GitHub

Make a [fine-grained token](https://github.com/settings/personal-access-tokens/new). Under **Repository access**, pick the repositories your nanos work in. Then add these repository permissions:

| Permission    | Access         | What for                                              |
| ------------- | -------------- | ----------------------------------------------------- |
| Contents      | Read and write | Clone, commit and push                                |
| Pull requests | Read and write | Open and answer them                                  |
| Issues        | Read and write | Open and answer them                                  |
| Actions       | Read-only      | See whether checks pass, and why one failed           |
| Workflows     | Read and write | Only if nanos may change files in `.github/workflows` |

GitHub adds Metadata by itself. Leave out the rest, above all Administration and Secrets. A nano that lacks a permission tells you which one, and you can change the token at GitHub without entering it here again.

With a token, Nanocrew also shows you how [pull requests](using.md#pull-requests) of private repositories stand. It only reads them for that, with the token of a connection that the nano may use.

A token is for the repositories of one account or organization, and an organization may have to approve it first. Nanocrew shows when it ends, if GitHub says so, and [reminds you](#when-a-key-or-sign-in-ends). Then enter a new one with **Replace token**.

**To let nanos push without signing in one by one,** turn on **Sign in git and gh with this token** on GitHub's page in Settings, under Apps. Then it works on the computer of every nano that may use the connection, also after a reset. It's off until you do. A nano's computer needs [internet access](computers.md#internet-access) for it. With more than one connection to GitHub, git uses the first one that has this on.

- Commands go by your [approval mode](using.md), not by the rules for GitHub's tools. “Only read” doesn't limit them either. Only the token's permissions do.
- A nano that works for another one only gets it if that one may use the connection too.
- Read [what else can use it](security.md#tools-that-are-signed-in).

### Treg

You sign in to Treg with your account. If you'd rather use an API key of your team there, choose “Use an API key instead”. Nanocrew checks it by asking for your balance, which is free.

### Google Maps

You need a project at Google Cloud with billing. The page shows each step. A nano can then find places, with ratings and opening hours, plan routes and look up the weather. It answers with text and links, not with a map.

- [Google charges you](https://developers.google.com/maps/billing-and-pricing/pricing) above a number of free requests each month. So its tools ask you every time, in every mode, until you set one to “Always allow”. Only the two that look up a place's ID or a link are free.
- Google sees what your nanos look for.
- [Google's terms](https://cloud.google.com/maps-platform/terms/maps-service-terms) don't allow this with models that train on what they're sent, as some free ones do. They also limit how long results may be kept: up to two years in a chat.

**Mapbox** does much of the same, and only takes a sign-in with your account there. It has opening hours, but no ratings. [It charges you](https://www.mapbox.com/pricing) above a free limit too, so it asks in the same way, except for tools that only calculate, such as a distance. Nanos can't show the maps it draws yet.

## Hosting

With Railway, Render or DigitalOcean connected, a nano can start servers you pay for, and change or delete what's live. So their tools ask you every time, in every mode, until you set one to “Always allow”. Only Railway's tools that just look go by your usual rules.

## Data from many services

Treg and Monid have search, company data and more from many services. The company behind each is in between, and sees what your nanos send and get. You pay for each use, so they ask you every time until you set a tool to “Always allow”.

## Services that aren't in the list

Under “Can’t find your app?”, below the list, are the other ways:

- **Search [Composio](#composio-for-most-apps)**, if it's turned on.
- **Search the public list of MCP servers.** Anyone can add to it, and Nanocrew hasn't checked what's in it. What you search for goes to registry.modelcontextprotocol.io.
- **Enter the address of an MCP server**, also one you run yourself.
- **Add an API** that has an OpenAPI description.

If a server only lets in registered apps, choose “Use my own app”.

## When a service asks you

Some services want to hear from you before they go on, not only from your nano. Their question is a card in the chat and on the Approvals page. It names the service and shows its own words, with the choices as it wrote them. Pick one, and the nano goes on.

- **It comes on top of your own rules.** If your nano asks you before it uses the tool, you first get Nanocrew's card and then the service's. Allow the tool always, and only the service's is left.
- **"Always allow" on that card is the service's.** Google, for example, remembers it for 90 days. Nanocrew can't take it back for you, but you can, at Google: [how to remove it](https://developers.google.com/workspace/guides/mcp-elicitation). It changes nothing about your rules here.
- **Don't answer** ends it. The service hears nothing, and nothing is done.
- **Only you can answer,** and only in the app. No model answers for you, also not on Auto or Never ask. In a chat app you get the question with a link.
- **Never enter a password or a key.** Nanocrew refuses questions that ask for one, and your nano tells you about it.
- **A question can run out,** at Google after 7 days. Then nothing was done, and your nano can ask anew.

This works with services that speak the newest version of MCP, and with questions that are a form. Nanocrew can't show it yet when one wants you to open a web page instead.

## Many tools at once

You can connect many services without slowing your nanos down. Once a nano has more than 12 connected tools, or a few very long ones, it only gets their names, and looks up the ones it needs. What you set for each tool stays the same. A nano can use up to 500 of them. What's left out says so on the connection's page, where you can block tools it doesn't need.
