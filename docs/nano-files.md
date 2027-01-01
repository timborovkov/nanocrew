# Give a nano to someone else

Save a nano as a file, send the file however you like, and whoever gets it can import it into their own Nanocrew. Nanocrew doesn't upload it or make a link to it.

## Save the file

1. Open the nano's profile and choose **Save as a file** from the menu there. In a shared space, whoever hired the nano and the space's owners can do that.
2. Look at its profile, which always goes in, and tick the skills, routines and memories that should go along. Nothing is ticked at first.
3. Press **Save the file**.

Read all of it before you give it away. Nanocrew can't tell whether a text names someone or says something private.

| In the file                                                                                | Never in the file                                                                                       |
| ------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------- |
| Its name, role, instructions, how other nanos see it, colour, and its pattern or character | A picture you uploaded, because it may show someone                                                     |
| Skills of yours that you tick                                                              | The files of a skill, only their names, and where a skill came from                                     |
| Routines of yours that you tick, with their schedules and what else starts them            | Addresses and keys of webhooks and GitHub, commands that check first, and what waits for something once |
| Memories that you tick                                                                     | What it remembers for others in the space, or shares with other nanos                                   |
|                                                                                            | Keys, connections, saved logins, rules, when it asks, models, chats, files, and who wrote what          |

You can only give away what's yours, which for a memory means that you wrote it or were the last to change it. Skills, routines and memories that nobody has checked yet stay here as well. Say that they look right first, and they can go in. The page says what stays here.

What looks like a key or a password in a text is taken out, and so are the addresses that lead to your Nanocrew: the one in `APP_URL`, and those where you or others in the space opened it since it last started. You see what kind of thing it was and where. Keys are found by how they look, so some can be missed. Several empty lines in a row become one.

## Bring it in

Choose **Import** beside **New nano**, then **Another Nanocrew**, and the file. It's treated [like any other import](import.md#good-to-know): you see all of it first, what comes over stays marked until you've checked it, and every routine starts paused. A file doesn't count for more because Nanocrew made it, since anyone can change one.

Schedules go by the timezone of your own account. If that's another one than in the file, check the times. Webhooks and GitHub get new addresses, and you make their keys.

## The format

A file is JSON, so you can open it in any text editor. Its name ends in `.nano.json`, and it holds one nano.

```json
{
    "format": "nanocrew-nano",
    "version": 1,
    "nano": {
        "name": "Pip",
        "role": "Reporter",
        "introduction": "Writes the weekly report.",
        "instructions": "Write the weekly report. Keep it short.",
        "look": { "color": "#3366cc", "pattern": 77 },
        "skills": [
            {
                "name": "weekly-report",
                "description": "How we write the weekly report.",
                "steps": "1. Read the notes.\n2. Write five lines.",
                "files_left_out": ["scripts/report.sh"]
            }
        ],
        "routines": [
            {
                "name": "Weekly report",
                "instruction": "Write the report.",
                "schedules": [{ "kind": "weekly", "time": "16:00", "weekday": 5 }],
                "timezone": "Europe/Berlin"
            }
        ],
        "memories": ["The team writes on Mondays."]
    }
}
```

- `format` and `version` have to be there. A file with a higher version than 1 is refused, and Nanocrew says to update first. Everything else can be left out.
- `introduction` is how other nanos see it.
- `look` has a `color` like `#3366cc`, a number for the `pattern`, and maybe a `character`, which is the name of one that comes with Nanocrew. It gets another look if Nanocrew doesn't know this one.
- A routine's `schedules` each have a `kind`: `hourly` with a `minute`, `daily` or `weekdays` with a `time`, `weekly` with a `weekday` from 1 for Monday and a `time`, `monthly` with a `day` and a `time`, `interval` with `minutes`, `cron` with a `cron` expression, or `once` with `at`, like `2030-01-31T09:00`. The times are in its `timezone`.
- A routine can also have `"webhook": true`, a list of events in `github` (`push`, `issues`, `pull_request`, `pull_request_review`, `pull_request_review_comment`, `issue_comment`, `workflow_run`), and `only_when`, a list of words of which an event has to contain one.
- If Nanocrew doesn't know any of the events in `github`, it doesn't pick another one for you.
- Anything Nanocrew doesn't know is left out, and you're told its name. A schedule with something in it that Nanocrew doesn't know isn't used at all, and you're told what it said.

A file can have up to 4 MB, with 100 skills, 25 routines and 300 memories. A nano remembers up to 16,000 characters.
