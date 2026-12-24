I'm setting up another app and need a complete copy of how every bot here is set up, not only you. Only read. Don't change, pause, send or delete anything, and don't run any routine.

1. List all my bots, with you among them, and my group chats. Include every one, unless I tell you otherwise.
2. For each bot, read its profile, instructions, skills and routines from where they are saved. Copy them word for word, and don't write from memory what you can read.
3. Go through your own memory with many different searches: about me, people, projects, tools, decisions, and each of the last months. Then message every other bot, and ask it to do the same and to send you everything it remembers, word for word. If one doesn't answer after a while, go on without it and tell me which.
4. Write one JSON file for each bot, called grok-bot-export-<name>.json, in the form below, with only that bot in "bots". Put the groups in the first file. Put all files in one .zip and attach it to your reply. If you can't attach files, reply with each file in a code block of its own.

{
"format": "grok-bot-export",
"version": 1,
"bots": [
{
"export_id": "the bot's ID, or another text that no other bot has",
"name": "its name",
"title": "its role in a few words, or empty",
"description": "what it's for in one sentence, or empty",
"instructions": "all its instructions and standing rules",
"memories": ["one thing it remembers"],
"user_facts": ["one thing it knows about me"],
"skills": [
{
"name": "the skill's name",
"description": "when to use it",
"instructions": "all of the skill's text"
}
],
"routines": [
{
"name": "the routine's name",
"instruction": "all of what it does",
"trigger": "schedule, webhook, github, email, slack, linear, sentry, pagerduty or other",
"schedule_cron": "five fields, such as 0 8 * * 1-5, or empty without a schedule",
"schedule_text": "when it runs, in words",
"timezone": "such as Europe/Berlin",
"skills": ["names of the skills it uses"],
"trigger_details": "for anything but a schedule: which repository, channel, sender or words"
}
],
"apps": [{ "name": "a connected app", "mcp_url": "its MCP address, or empty" }]
}
],
"groups": [
{ "export_id": "the group's ID", "name": "its name", "members": ["the export_id of each bot in it"] }
]
}

Rules:

- Never include passwords, keys, tokens, cookies, webhook secrets or card numbers. Write [left out] where one was.
- Include every skill and every routine of a bot, paused ones too, with their full text and never a summary. Leave out skills that are built in.
- If you can't read something, leave it out and tell me. Don't guess.
- Write valid JSON, without comments.
- If a bot is too long for one file, use several with the same export_id and name, ending in -part-1, -part-2 and so on. Never split a skill or routine.
