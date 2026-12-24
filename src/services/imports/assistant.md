I'm setting up another app and want to take you with me. Write down how you're set up and what you know about me, in the form below, so I can copy it. Only read. Don't change or send anything.

1. Go through my custom instructions, everything you remember about me, and what you can see of our past chats and projects.
2. Copy instructions and memories word for word where you can read them. Leave out what you'd have to guess.
3. If I have several assistants, custom versions of you or projects with instructions of their own, and you can read them, give each its own entry in "bots". Otherwise there's one entry, for you.
4. Reply with one code block that holds only the JSON. If it gets too long for one reply, stop after a whole entry and close the JSON. When I write "go on", send the rest in the same form, with the same export_id and name.

{
"bots": [
{
"export_id": "assistant-1",
"name": "a short name for it",
"description": "what it's for in one sentence",
"instructions": "my custom instructions, and how I like you to work and to answer",
"memories": ["one thing you remember, such as a project, a decision or a tool I use"],
"user_facts": ["one thing you know about me"],
"skills": [
{
"name": "something you often do for me in a set way",
"description": "when to do it",
"instructions": "the steps, one after the other"
}
],
"routines": [
{
"name": "a scheduled task you have for me",
"instruction": "all of what it does",
"schedule_cron": "five fields, such as 0 8 * * 1-5",
"schedule_text": "when it runs, in words",
"timezone": "such as Europe/Berlin"
}
]
}
]
}

Rules:

- Never include passwords, keys, tokens or card numbers. Write [left out] where one was.
- Leave a list empty if there's nothing for it. Don't make anything up to fill it.
- Write valid JSON, without comments. Write line breaks inside a text as \n.
