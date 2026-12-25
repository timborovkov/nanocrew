# Connect other services

In Settings, under Connections, pick an app and sign in. Your nanos can then use it. Choose which nanos may, and when they ask you first.

Your sign-in is yours. Nobody else can use it or see it, also not in a shared space. But everyone in the space reads what a nano writes there from what it found.

## A one-time set-up

Google Calendar, Gmail, Google Drive, Slack, HubSpot and Asana only let in apps that someone registered with them. So Nanocrew needs an app of your own there. You register it once, and then it's a click and a sign-in like everywhere else. One app at Google works for Calendar, Gmail and Drive.

Pick the app under Connections. The page shows each step, with links to the right places and the address to copy.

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

### Slack

The app works for people in the workspace you make it in. An admin may have to approve it.

## Something with a token

GitHub needs a token. The page links to where you make one. Give it access to only what your nanos need.

## Services that aren't in the list

Enter the address of any MCP server, or add an API that has an OpenAPI description. If a server only lets in registered apps, choose “Use my own app”.
