---
paths:
    - 'src/actions/audit/**'
    - 'src/models/audit_entry.rs'
    - 'src/http/handlers/**'
    - 'src/actions/approvals.rs'
    - 'src/ai/tools/**'
    - 'src/routes/**'
    - 'resources/js/components/activity/**'
    - 'resources/js/pages/Settings/Activity.tsx'
    - 'tests/{access,activity}.rs'
---

# The activity log

- An entry only holds numbers and our own words. `audit::Record` takes nothing else, so never give it a field for a text. What a thing is called is looked up in `audit::reading`, where it's known who's looking. The one exception is the name of a nano that's being deleted.
- Entries are only added. A trigger in the database refuses any change, and only `audit::forget_old` and deleting a space delete them.
- **A new route** says in the table of `tests/access.rs` what it logs, or why nothing. Log what changes who may do what, what leaves Nanocrew, and what can't be undone. Where something other than a route can cause it, such as an answer from a chat app, it's logged in the action they share.
- **A new kind of entry** goes into `Did`, with words that come after a name, and into that table or `CAUSED_ELSEWHERE` beside it, with the test that causes it.
- **A new tool** is logged by itself, by the gate (`audit::calls::log`), when its call starts or is refused. Give it words in `calls::words`. Only if it does nothing but look does it go into `ONLY_LOOK`. A tool nobody gave words is logged as “used something it doesn’t have”, and a test fails.
- Save an entry in the transaction that changes what it's about. If that isn't there, save it right after.
- `is_private` follows what the chats keep private (`transcripts::PERSONAL_TOOLS`). Owners then only get the line and who allowed it, and the filters must not tell them more than the lines do.
- What's only someone's own, such as a rule, has no `space_id`, so the space's owners never see it.
- Whoever runs the install reads `Area::Account` and `Area::Install`, without names of spaces, nanos or anything in them.
- A cell of the CSV that a spreadsheet could run gets a `'` in front (`services::csv`).
- The page doesn't follow along while it's open, so nothing here calls the feed.
