Please pack up yourself and my other Grok Bots, so I can set you all up again in Nanocrew. I need one JSON file about every bot, inside a .zip that I can download.

**First, collect.** Send each of my other bots the part of this message from "The file" on, and have it answer for itself, because each one knows its own setup best. If a bot doesn't answer, add it with its name only and tell me. This is a copy: every bot, routine and connection stays exactly as it is.

**The file**

```json
{
    "nanocrew": 1,
    "crew": [
        {
            "key": "scout",
            "name": "Scout",
            "role": "Research",
            "job": "Finds out what others missed.",
            "how_it_works": "Every rule and instruction this bot follows.",
            "remembers": ["The team meets on Mondays."],
            "about_owner": ["Prefers short answers."],
            "skills": [
                {
                    "name": "Weekly summary",
                    "use_when": "On Fridays.",
                    "how": "1. Read the notes.\n2. Sum them up."
                }
            ],
            "routines": [
                {
                    "name": "Morning news",
                    "does": "Read the news and send me the three that matter.",
                    "uses": ["Weekly summary"],
                    "starts": [
                        {
                            "on": "schedule",
                            "cron": "0 8 * * 1-5",
                            "words": "weekdays at 8",
                            "timezone": "Europe/Berlin"
                        },
                        { "on": "webhook", "from": "Sentry", "about": "new errors in the shop" }
                    ]
                }
            ],
            "connected": [{ "name": "Notion", "url": "https://mcp.notion.com/mcp" }],
            "own_files": ["notes/plan.md"]
        }
    ],
    "teams": [{ "name": "Newsroom", "who": ["scout"] }]
}
```

Scout is made up. Put my real bots there, and leave out whatever a bot doesn't have.

**What matters most**

- `how_it_works` becomes the bot's instructions, so it needs the original wording, not a summary. The same goes for `how` and `does`.
- `key` is any short word that no other bot has. `teams` are the groups my bots are in, with the keys of their members.
- `starts` lists everything that sets a routine off. `on` is `schedule`, `webhook`, `github`, `email`, `slack` or `manual`. For anything but a schedule, say in `about` what has to happen, such as the repository and the event.
- `own_files` is only a list of names. I'll move the files myself.
- Secrets stay behind. Wherever a password, key, token or card number would appear, put `[left out]` in its place.

**Then, hand it over.** Check that the JSON is valid, zip it and send me the .zip. If a bot won't fit in one file, spread it over several, each complete JSON with the bot's `key` and `name` in it and whole skills and routines. If you can't make files, reply with the JSON in a code block instead.
