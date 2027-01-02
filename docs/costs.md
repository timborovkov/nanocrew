# What it costs

Nanocrew is free. You pay your model's provider, and the places you choose for [computers](places.md), [web search](web-search.md), [meetings](meetings.md) and [phone calls](calls.md), if those cost anything.

Settings, under Usage, counts every answer from a model: which one, how many tokens, and about what it cost. It shows what you spent this month, each day, and by nano or model. Open one of those to see its tokens, or to show only that one. Where nothing has a known price, it compares tokens instead. An answer that was stopped or failed halfway may be missing or only partly counted, because the provider often doesn't say what it took. Work from before Nanocrew counted usage isn't there.

What you [dictate](voice.md) is listed in minutes, under Dictation. What you had [read aloud](voice.md#listen-to-an-answer) is listed in letters, under Reading aloud. A [voice chat in real time](voice.md#talk-in-real-time) and [phone calls](calls.md) are listed in minutes, under the nano. Trying a model on the welcome is under Trying out a model.

[Pictures](models.md#pictures) that a nano makes are listed under the nano, with what the provider said they cost.

When a longer chat goes quiet, its nano [looks back at it](using.md#memory-and-skills) to learn from it. That takes a request to its model or a few, which count like any other. You can turn it off in Settings, under Skills. The same goes for the reports to your [work history](work-history.md), if you connected one, which you turn off there.

If you have your nanos [tidy their memory](using.md#memory-and-skills) at night, each one that remembered something new sends one request to its model, or two if some of it isn't checked yet. That's off until you turn it on in Settings, under Shared memory.

**Costs are estimates.** Your provider's bill is what counts. OpenRouter and xAI say what each answer cost, and that's what Nanocrew shows. For the others, it gets the public price list from [models.dev](https://models.dev) at most once a day and keeps the price an answer got. A model that isn't on the list yet is tried again for two weeks. The same list says how much models can read and which can look at pictures. What a ChatGPT plan covers isn't in what you spend, and says "On plan".

OpenRouter tells Nanocrew what's left on a key, which you see in Settings, under Models. The other providers don't tell a normal API key, and OpenAI doesn't let other apps see what's left of a ChatGPT plan. For a plan you see there what your nanos used.

## Set a limit

In Settings, under Usage, press **Set a limit** to choose the most your nanos may spend in a month. You can also give one nano a limit of its own, in its profile. Neither is on by itself. In a shared space, they only count what nanos do for you. That includes what they do for [guests you invited](sharing.md#when-guests-write-to-the-nano), and for those that [a guest you let manage an artifact](sharing.md#let-a-guest-manage-it) invited.

At the limit, your nanos stop, also in the middle of something. They tell you why when you write to them. Routines skip their turns. A reminder waits, and so does what a nano [keeps at](using.md). You hear about it once, where you have [notifications](notifications.md) on. Raise the limit to go on right away, or wait for the next month, which starts at midnight UTC.

A limit goes by the same estimates, so set one at your provider too if you must not go over an amount. It also doesn't cover everything:

- An answer that's under way when you reach the limit is still paid for, so you can end up a little over. If several nanos work at once, each may finish one.
- A model without a known price never counts, such as one on your own server. A new price can take a minute or two to arrive after the server started. With `MODEL_LIST_URL=off`, only answers from OpenRouter and xAI have a price, so a limit counts nothing else.
- A [picture](models.md#pictures) that failed may still be paid for, and the provider doesn't always say. Usage then has it without a price.
- What a ChatGPT plan covers doesn't count, and nanos on it go on at the limit.
- Computers, paid web searches and other services you connected aren't in it.

## Pause everything

**Pause**, also under Usage, stops all your nanos at once, whatever they're doing for you. Questions that wait for your answer end too, they leave [meetings](meetings.md) they're in, and [calls](calls.md) they're on are hung up. Until you press **Resume all nanos**, they don't answer you, your routines don't run, and events from webhooks and GitHub are refused. What they were doing doesn't start again by itself, and what a nano keeps at stays paused until you let it go on in its chat. What it heard in a meeting or on the phone is in its chat, and it reads that once you write to it again.
