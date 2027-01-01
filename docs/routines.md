# Start routines from other apps

A routine is work a nano does by itself. It can have up to five schedules. It can also start when another app sends something, or when something happens on GitHub. Open the routine from its nano's chat to set that up, or ask the nano. A nano never sees an address or a key: you make the key in the routine and paste it yourself.

`APP_URL` has to be an address the other side can reach. What they send reaches the nano marked as from outside.

## When there's nothing to report

A routine can look often and only speak up when there's something to say. Tell it so in its instruction, such as “Check the site every hour, and only tell me when it's down”. A run that finds nothing then sends no notification and stays out of the chat. The routine's run history still lists it, as **Nothing to report**.

If a command can tell, [let it check first](#check-first). Then a run that finds nothing doesn't use your model either.

You always hear about a run that failed, got stuck, made an artifact or [has a question](using.md). A question waits until you answer it, and the routine goes on with its next runs meanwhile. When you press the button to run it now, it always answers.

## Check first

A routine that looks every ten minutes asks your model every ten minutes, also when nothing happened. With a command under **Check first**, the nano runs that on its computer before anything else, and only goes on if it finds something. You can write the command yourself, or ask your nano to.

| What the command does                         | What happens                                                                  |
| --------------------------------------------- | ----------------------------------------------------------------------------- |
| Prints something and ends with exit code 0    | The nano starts, and reads what it printed                                    |
| Prints nothing and ends with exit code 0 or 1 | The run is skipped. No model is asked, and you hear nothing                   |
| Anything else, or takes longer than a minute  | The check is broken. The run fails, and you hear about it like any other time |

For example, this finds the latest failed run of GitHub Actions, and remembers in a file what it has said before:

```sh
gh run list --repo you/shop --status failure --limit 1 --json url --jq '.[].url' > new.txt &&
    { cmp -s new.txt seen.txt || cat new.txt; cp new.txt seen.txt; }
```

- The run history lists each skipped run, and for a broken check what the command said. After five failures in a row the routine pauses.
- Errors without anything else count as broken, because in a pipe like `gh … | jq …` only the last command's exit code counts. So a command in a pipe has to say when it fails: write `curl -sSf`, not `curl -s`.
- The command runs in the nano's computer, with what that has: its files, its network, and your GitHub token if you [let commands use it](connections.md). Each check turns the computer on.
- What it prints counts as from outside, because it can hold a stranger's words. The nano gets the first 16 KB, and it isn't kept after the run.
- When a nano sets one up, it's asked about like any command: on Ask you see it first, and on Auto a model checks it. After that it runs each time without asking. If you block **Run commands** later, the check stops too.
- When you press the button to run the routine now, the nano always answers, also if the check finds nothing.

## Wait for something once

Ask a nano “tell me when the deploy is done, at the latest by six”. It makes a routine that looks now and then, or that starts with an event, and that has a deadline. As long as nothing happened, you hear nothing. Once it has, the nano tells you, and the routine is over. If it hasn't by the deadline, the nano looks one last time and tells you that it didn't happen.

You find it under the nano's routines, where you can change the deadline under **Wait until**. Empty that, and it becomes a routine that goes on for good. After five failures in a row it stops looking, also when an event comes, until you run it and that works. You still hear from it at the deadline. If you pause it, you hear nothing.

It looks every five minutes at most. With [GitHub](#github) it can start the moment something happens there.

## Webhook

Anything can start it that can send a `POST` request with the header it shows you, or one signed as on [standardwebhooks.com](https://www.standardwebhooks.com). A request that comes while the routine is still busy is refused with a 409, so the sender can try again.

## GitHub

Choose **Add GitHub**. Then open the repository's settings on GitHub, under Webhooks, paste the address and secret, and choose `application/json`. Then choose what starts the routine:

| In the routine                       | On GitHub, under "Let me select individual events" |
| ------------------------------------ | -------------------------------------------------- |
| Pushes                               | Pushes                                             |
| Issues                               | Issues                                             |
| Pull requests                        | Pull requests                                      |
| Reviews                              | Pull request reviews                               |
| Comments on code                     | Pull request review comments                       |
| Comments on issues and pull requests | Issue comments                                     |
| Finished workflows                   | Workflow runs                                      |

The first three are on when you add GitHub. Of workflows, only finished ones start it, whether they worked or not. Of reviews and comments, only new ones do. In a public repository anyone can write a comment, and each one then uses your model. Choose words below to let fewer in.

A nano that uses your GitHub account also hears what it wrote itself. It's told so, and then has nothing to do.

GitHub doesn't send an event again by itself, so up to 10 wait while the routine is busy. Pausing or stopping the routine drops them, and so does a change after which they no longer fit. A run that already has its place in the queue keeps it. If a run failed, or never got its turn, send its event again from GitHub.

## Only some events

With words under **Only when an event contains**, an event starts the routine only if it holds one of them. Upper and lower case are the same. Other events are listed as skipped, without what they said, and don't use your model.

Words after the first 16 KB count too, but a nano only gets to see those 16 KB.
