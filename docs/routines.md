# Start routines from other apps

A routine is work a nano does by itself. It can have up to five schedules. It can also start when another app sends something, or when something happens on GitHub. Open the routine from its nano's chat to set that up, or ask the nano. A nano never sees an address or a key: you make the key in the routine and paste it yourself.

`APP_URL` has to be an address the other side can reach. What they send reaches the nano marked as from outside.

## Webhook

Anything can start it that can send a `POST` request with the header it shows you, or one signed as on [standardwebhooks.com](https://www.standardwebhooks.com). A request that comes while the routine is still busy is refused with a 409, so the sender can try again.

## GitHub

Choose **Add GitHub**. Then open the repository's settings on GitHub, under Webhooks, paste the address and secret, and choose `application/json`. It can start for pushes, issues and pull requests.

GitHub doesn't send an event again by itself, so up to 10 wait while the routine is busy. Pausing or stopping the routine drops them, and so does a change after which they no longer fit. A run that already has its place in the queue keeps it. If a run failed, or never got its turn, send its event again from GitHub.

## Only some events

With words under **Only when an event contains**, an event starts the routine only if it holds one of them. Upper and lower case are the same. Other events are listed as skipped, without what they said, and don't use your model.

Words after the first 16 KB count too, but a nano only gets to see those 16 KB.
