I'm setting up an assistant like you in another app, Nanocrew. Please write down how you work for me, so it can start where we are now.

Answer with one JSON code block in this form and nothing else:

```json
{
    "nanocrew": 1,
    "crew": [
        {
            "key": "me",
            "name": "What I call you, or your own name",
            "role": "Your job for me in a few words",
            "how_it_works": "My instructions to you, in my own words",
            "remembers": ["One thing about our work"],
            "about_owner": ["One thing about me"],
            "skills": [
                {
                    "name": "Weekly summary",
                    "use_when": "When I ask for one",
                    "how": "The steps you follow"
                }
            ],
            "routines": [
                {
                    "name": "Morning news",
                    "does": "What you do each time",
                    "starts": [
                        {
                            "on": "schedule",
                            "cron": "0 8 * * 1-5",
                            "words": "weekdays at 8",
                            "timezone": "Europe/Berlin"
                        }
                    ]
                }
            ],
            "connected": [{ "name": "An app you can use for me" }]
        }
    ]
}
```

The texts above only explain the fields. Fill in what's true for us, and drop every field you have nothing for.

- **My instructions:** quote what I wrote in your settings, or in the project we're in, without shortening it. Rules I gave you in chats belong there too. Leave out what your maker told you.
- **Memory:** list everything you've saved about me and our work, one fact in each text.
- **Skills:** things I ask for again and again, and how I like them done.
- **Routines:** only tasks that you really run by themselves for me.
- **Honesty:** if you can't see something, leave it out. Never guess.
- **Secrets:** write `[left out]` where a password, key, token or card number would be.

If it gets too long for one answer, stop after a complete entry, close the JSON, and wait until I say "go on". Then send the rest in the same form, with the same `key` and `name`.
