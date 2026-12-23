# Spaces and invites: working notes

Working notes for this branch only. Delete this file before the pull request is marked ready.

This slice changes who may see what, everywhere. It merges last in wave 3 and takes in the other three. Write down every table and route and its rule before you start, and test all of them.

Build:

- A **space** holds nanos, groups, chats, memory (shared memory is per space), routines, pages, uploads and computers. Everyone gets one private space, and today's data moves into it with nothing lost. Create, rename, switch, delete.
- **Invites:** a link that works once and expires after 7 days, stored hashed, that the owner can cancel. It works for someone without an account too, even when sign-up is closed, and only for that one account. Show who invites and to what before they join. By email only if mail is set up.
- **Members:** the owner can remove people, others can leave. What a leaver made passes to the owner, with routines paused, and their runs stop. The last owner can't leave.
- **Shared in a space:** nanos, chats, memory, routines, the computer. **Each person's own:** models and keys, connections, approval mode and rules. A run uses the accounts and approval rules of whoever messaged the nano, and only that person can answer its approvals. A routine runs as its owner. Chats show who wrote what, to people and to the model.
- One member's words must never count as another's yes, and one member's key must never pay for another's run.
- Nanos ask only nanos in the same space.

Leave out: organisations, private chats per member, sharing one nano, locks and policies, export.

**Settled:** the five recommendations under "Open questions" stand. The plan below was written before app connections, routines and approval rules were finished, so check it against the code first.

## Where it stands

Steps 0 to 8 are built. Step 9 waits for groups and the other slices. What's different from the plan below, after checking it against the code:

- `Place`, `delegation`, helpers, groups and exchanges aren't in this branch yet, so every line about them is still open.
- The plan left out some tables: `unread_tools`, `retired_slugs`, `leftover_computers` and `usage_records`. The first two and the last are a person's, the third is the system's. It also left out the ChatGPT sign-in routes and `/settings/usage`, which are personal, and `POST /routines/{routine}/vouch`, which is for the routine's own person.
- Stopping didn't end a waiting run. It does now, and turns down what the run asked.
- Editing someone's routine doesn't take it over by surprise. There's a button for that, and its words stay marked until the new person has checked them.
- When someone leaves, `writer_id` and `name_by`, `role_by` and `job_by` stay theirs. Passing them on would make a leaver's words count as the owner's.
- An invite's token is after the `#` instead of in the path, because the request path is part of every log line. Cancelling an invite deletes it, so there's no `cancelled_at` or `used_by`.
- There's no "Wipe computer" when someone leaves. The dialog points to resetting a nano's computer.
- The server's own model is only for the first person, unless `SHARE_SERVER_MODEL` is on. Say so in the release note, because others lose it on upgrade.

---

# Plan: spaces and invites (`wave3/spaces`)

## The design in five lines

- **Space** decides who can see and change a thing. One function, `spaces::role(user, space_id) -> Option<Role>`, is the only membership check. Every shared policy calls it. Policies may be async and query the database (framework docs, `authorization.md`).
- **Person** decides whose accounts and whose yes. New column `runs.user_id`, the run's _person_: set when the run is queued, never changed, and the only source for model, key, connections, mode and rules.
- Models, connections and rules keep their `user_id` and today's policies.
- Rename `nanos/groups/memories.user_id` to `creator_id`, so the compiler finds typed uses of the old meaning. Raw SQL and frontend need a search.
- No roles beyond owner and member. No policy engine.

## 1. Tables

New:

| Table           | Columns                                                                        |
| --------------- | ------------------------------------------------------------------------------ |
| `spaces`        | name, deleted_at                                                               |
| `space_members` | space_id, user_id, role; unique pair                                           |
| `space_invites` | space_id, invited_by, token_hash (unique), email null, expires_at, used_at     |
| `nano_choices`  | user_id, nano_id (unique pair), approval_mode, model_connection_id, model_name |

`nano_choices` is needed because mode and model sit on `nanos` today. Otherwise one member's "never ask" or model would apply to everybody.

| Table                             | Belongs to                          | Change                                                                                             |
| --------------------------------- | ----------------------------------- | -------------------------------------------------------------------------------------------------- |
| users                             | person                              | `space_id` null: last opened                                                                       |
| sessions, cache, jobs             | person / system                     | none                                                                                               |
| nanos                             | space                               | `space_id`; `creator_id`; `job_by` (who last wrote the job). Mode and model move to `nano_choices` |
| agent_conversations, messages     | space, through the nano             | writer's id in message `meta`; no column. No foreign key to nanos, so code must delete them        |
| runs                              | both                                | `user_id` = the person; space through the nano                                                     |
| uploads, screenshots              | space, through the nano             | none; an upload's sender comes from its run                                                        |
| memories                          | space                               | `space_id`; shared memory = space with no nano                                                     |
| model_connections, approval_rules | person                              | none                                                                                               |
| routines                          | both                                | keep `user_id` (its owner); space through the nano                                                 |
| webhook_deliveries                | the routine's                       | none                                                                                               |
| groups                            | space                               | `space_id`, `creator_id`                                                                           |
| seats, helpers                    | through group / run                 | none                                                                                               |
| group_messages                    | space                               | `user_id` for people's messages (today, no author means the owner)                                 |
| exchanges                         | both                                | `user_id` now means the run's person                                                               |
| mcp_servers, mcp_tools            | person                              | none                                                                                               |
| mcp_server_nano                   | person's choice about a shared nano | none; `all_nanos` means "all nanos, when I'm the one asking"                                       |

**Backfill, one migration**

1. One space per user, including users without nanos, with an owner membership.
2. `space_id` from the old `user_id` on nanos, groups and memories.
3. `runs.user_id` from the nano's old owner (today every routine has the same owner).
4. `group_messages.user_id` from the group's owner where there's no author.
5. Copy each nano's mode and model to `nano_choices`; `job_by` = creator.
6. Compare counts and fail on any null.

**SQLite**

- Adding a foreign key or changing a column rebuilds the table. That is safe _inside a migration_: the framework turns foreign keys off around it and checks every reference before committing. In an ordinary transaction with referencing rows it refuses.
- A NOT NULL column can't be added to a table with rows. Add it nullable, backfill, then `.change()` it.
- Rename works in place. Dropping `nanos.model_connection_id` needs `drop_foreign` as well.
- Rebuilds copy the table: say "back up first" in the release note. Test that the indexes survive.
- User foreign keys on shared tables cascade today, so deleting a user would delete shared nanos. Make them restrict.
- Order trap: messaging (`13xxxx`) and replies (`14xxxx`) sort after `12xxxx`. Changes to their tables need a later name, such as `15xxxx`.

## 2. Access

"Member" = `spaces::role` through the policy; outsiders get 404. **(!)** = a member could see or do something meant for one person.

| Route                                                                | Now         | After                                                                                                       |
| -------------------------------------------------------------------- | ----------- | ----------------------------------------------------------------------------------------------------------- |
| Login, register, `/up`, version, `/oauth/client.json`                | public      | same; register also creates the private space                                                               |
| `/`, `/nanos/new`, `/groups/new`                                     | signed in   | current space only                                                                                          |
| POST `/nanos`, `/groups`, shared memory                              | signed in   | member of the posted `space_id`, so an old tab can't write elsewhere; a group's nanos must be in that space |
| GET nano **(!)**                                                     | owner       | member. Model, mode, connection names, cards and errors are the viewer's own                                |
| PATCH / archive / DELETE nano, computer, files, uploads, screenshots | owner       | member                                                                                                      |
| POST message                                                         | owner       | member; the run is the sender's                                                                             |
| POST approvals **(!)**                                               | owner       | member, **and** the waiting run's person; others get 404                                                    |
| Nano stop                                                            | owner       | member (section 3)                                                                                          |
| PUT nano model or mode **(!)**                                       | owner       | member; writes only their `nano_choices`                                                                    |
| Memory, per nano or shared                                           | owner       | member                                                                                                      |
| Routine create                                                       | owner       | member; owner is the creator                                                                                |
| Routine PATCH **(!)**                                                | owner       | member may pause it; its owner may change it; taking over is a route of its own                             |
| Routine DELETE, stop                                                 | owner       | member                                                                                                      |
| Routine run, resume **(!)**                                          | owner       | its owner; others take it over first                                                                        |
| Routine webhook open / close **(!)**                                 | owner       | open: its owner, key shown only to them. Close: member                                                      |
| `/api/webhooks/{id}`                                                 | key         | key, plus its owner is still a member                                                                       |
| Groups: show, edit, messages, stop                                   | owner       | member                                                                                                      |
| Models, connections, rules, timezone, approval settings              | that person | unchanged. Their nano pickers list all the person's spaces                                                  |
| OAuth callback                                                       | session     | unchanged                                                                                                   |
| New: switch, leave                                                   | -           | member                                                                                                      |
| New: rename, delete, invites, remove, make owner                     | -           | space owner; a member gets 404                                                                              |

Also:

- **Shared props:** crew, groups and archived come from the space of the nano or group on screen, else `users.space_id`. Add `spaces`.
- **Feed (!)**: `Envelope.user_id` becomes `Space(id)` or `Person(id)`. Drafts carry text, so a five-minute stream must not outlive a membership. Removing someone sends a membership event, and the stream reloads its spaces before passing anything later. Settings events stay `Person`. Drafts of tool arguments and failure details follow the card rules below.
- **Browser history**: turn on Inertia's `encrypt_history`, and leave the page on a 404.

| Background job                      | After                                                   |
| ----------------------------------- | ------------------------------------------------------- |
| `recover-runs`, workers             | re-check membership of the run's person before starting |
| `start-due-routines`                | same, plus the space isn't deleted                      |
| `expire-approvals`, `sweep-uploads` | unchanged                                               |
| MCP refresh and token renewal       | only the run's person's servers                         |
| Nano deletion                       | unchanged; space deletion reuses it                     |

## 3. Whose accounts and whose yes

| Run starts from                                | Person                                                               |
| ---------------------------------------------- | -------------------------------------------------------------------- |
| Message, or a group post (every nano it wakes) | the sender                                                           |
| Steered message                                | only the same person's messages may join; `steering::join` checks    |
| Routine, webhook                               | the routine's owner                                                  |
| Routine made by a nano                         | the person of the run that made it                                   |
| Nano asking a nano, the answer, any chain      | the asking run's person, carried in `Place`; both nanos in one space |
| Helper                                         | its run's person                                                     |
| Resume after approval, crash recovery          | `runs.user_id` from the row                                          |

Today `ChosenModel`, `approvals::standing/rules/always_allow`, `Connections`, `routines::zone`, `delegation::is_trusted` and helpers all start from the nano's owner. They should take the run (or its person) instead of the nano, so passing the wrong one doesn't compile. The mode is the person's choice for that nano, else their account's.

Check membership when a run is queued, claimed, answered and before each step. A model connection or server must belong to the run's person.

**Where two people's words meet**

| Place                                             | What should happen                                                                                                                                                                                                                                |
| ------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| B writes while A's run works                      | Waits as B's own run, in order. Never steered in                                                                                                                                                                                                  |
| Held messages picked up by a later run            | Only that person's                                                                                                                                                                                                                                |
| Shared chat history                               | Label each message with the writer's name and id, using the existing quoting so a name can't fake a label. The prompt says who the nano works for now; others' words are information, not instructions. Unlabelled old messages are the creator's |
| Automatic reviewer (`owner_words`)                | Sees only the run's person's words as intent                                                                                                                                                                                                      |
| Nano's job, last edited by B                      | Not A's intent. The reviewer is told B wrote it                                                                                                                                                                                                   |
| Shared or nano memory, files                      | Same: information                                                                                                                                                                                                                                 |
| Another member's words are in what the model sees | Marks the run `outside`, so Auto is stricter                                                                                                                                                                                                      |
| Never ask, in a space that has or had others      | Connected tools still ask, unless the tool is on "Always allow" (question 2)                                                                                                                                                                      |
| A's approval is waiting                           | B sees "Waiting for Alice" without buttons, arguments or connection details, and the nano goes on working for B                                                                                                                                   |
| "Always allow"                                    | Saves to the run's person's rules                                                                                                                                                                                                                 |
| B presses Stop                                    | Stops the current run, whoever it's for, and B's own waiting and queued ones. A's cards and queued messages stay. A stop isn't a yes                                                                                                              |
| B replies to A's message                          | The quote says who wrote it, on the page and to the model, and counts as outside content                                                                                                                                                          |
| A's paused run goes on after work for B           | Its own part starts after the last of B's messages, so nothing private of B's reaches A's provider                                                                                                                                                |
| B edits A's routine                               | B takes it over first: that clears the webhook, recomputes its times in B's timezone and marks its words until B has checked them                                                                                                                 |
| Group question answered by B                      | Routed to the asking nano, but as B's run. It doesn't answer A's approval                                                                                                                                                                         |
| Two connections with the same short name          | Resolve only among the run's person's servers. History shows others just the tool's name                                                                                                                                                          |
| A run fails on A's key or quota                   | A sees why; others see that it failed                                                                                                                                                                                                             |

A's provider receives B's messages and files from the shared chat. The join page must say so.

## 4. Joining, leaving, removing, deleting

**Join**: add the membership, send a feed event, open the space. All existing chats become visible. No account or setting is copied.

**Leave, or be removed** (one function):

1. In one transaction, refuse if they're the last owner, then delete the membership _first_, so nothing new can be queued.
2. Their runs in this space: queued → stopped; running → stopping; waiting → calls declined, then stopped. Their exchanges and helpers end through `delegation::stop`.
3. Their routines go to the owner who removed them, else the longest-standing owner: paused, no next time, webhook closed and key cleared.
4. `creator_id` on nanos, groups and memories goes to the same owner. `job_by` and the other writers stay. `runs.user_id` stays as history.
5. Delete their `nano_choices` and `mcp_server_nano` rows for these nanos, cancel invites they sent, clear `users.space_id`.
6. After commit: stop workers, wake the nanos for others' queued messages, send feed events.

- **Open pages**: the feed ends and the next request is 404.
- **An action already sent to a tool** can't be recalled. No further step starts.
- **Secrets**: keys and connection secrets were never copied; they stay with the leaver.
- **Sign-ins in the nano's browser**: the computer is shared and we can't tell whose sign-ins are there. Tell the leaver to sign out at the site, and offer the owner "Wipe computer", saying it deletes files too.
- **Secrets typed into chats or files** stay. Say so on the leave dialog.

**Delete a space**: owner types its name; refused if it's their only space.

1. Set `deleted_at`. `spaces::role` now returns nothing for everybody.
2. Stop all runs, pause routines, close webhooks, cancel invites.
3. Per nano, reserve it and run the existing `nanos::retire` (container, volume, conversations, uploads), then remove groups' conversations, then the space row.
4. A periodic job finishes this after a crash. Never rely on the database cascade alone: it would leave conversations, files and containers behind.

## 5. Invites

- Token: 32 random bytes. Store only its SHA-256. Show the link once. Keep the path out of logs.
- `GET /invite#{token}`: public. The page posts the token, throttled, and the session keeps its hash. Shows the inviter, the space name, what will be shared and where messages go. Opening it uses nothing up, so link previews are harmless.
- **Has an account**: sign in, return, press Join (POST).
- **No account, sign-up closed**: the invite page has its own form. It calls the same account-creation function as sign-up and never changes `registrations::is_open`. The token is claimed in the same transaction, so it allows exactly one account.
- **Claim**: one conditional `UPDATE` (unused, not cancelled, not expired, space alive, inviter still an owner), then account, private space and membership, all in one transaction. With two people at once, one update changes a row; the other person's whole transaction rolls back, with no stray account.
- A form error or already being a member doesn't use it up. Reopening it as the person who used it goes to the space.
- Unknown, used, expired and cancelled links show the same page, without the space's name.
- Owners list and cancel open invites. Cap open ones per space.
- Email only when a real mailer is set (the default is `log`, which would write the link to the log, so hide the option then). The address is prefilled, not enforced.

## 6. Build order

Each step passes all tests on its own.

| #   | Step                                                                               | Needs                                |
| --- | ---------------------------------------------------------------------------------- | ------------------------------------ |
| 0   | `runs.user_id`; pass the person through everything in section 3. No visible change | wave 2 merged                        |
| 1   | `nano_choices`                                                                     | 0                                    |
| 2   | Spaces, members, backfill, renames; private space at sign-up                       | 0                                    |
| 3   | `spaces::role`, policies, queries, props, shared memory by space                   | 2                                    |
| 4   | Feed audience                                                                      | 3                                    |
| 5   | Two people in one chat: labels, steering, stop, approvals, reviewer, routines      | 1, 3, 4                              |
| 6   | Leave, remove, delete                                                              | 5                                    |
| 7   | Invites                                                                            | 6. Don't ship joining before 5 and 6 |
| 8   | Switcher, members and invite pages, names in chats                                 | alongside 3-7                        |
| 9   | Take in the other wave 3 slices                                                    | they merge                           |

Steps 0-8 need only the four wave 2 branches. Step 0 is worth merging early, so other slices build on it.

Step 9, from the other slices' plans: skills are personal. Pages belong to the space, and only a person can share one publicly. A Telegram link is personal, runs as that person, gets only their approvals, and drops the nano when they leave. Replies keep the original writer's name.

**Tests that prove no leak**

1. A table of every route × outsider, member, owner, ex-member. It compares itself with the app's route list, so a new route without an entry fails.
2. Feed: outsiders get no event or draft, and an ex-member gets none after removal on a stream already open.
3. Props as B contain none of A's key, connection names, mode, error text or call arguments.
4. Two people with different fake models and servers: record which key each run type used, including asks between nanos, helpers, groups, resume and recovery.
5. B can't answer A's approval, by button, message or group reply. "Always allow" changes only the presser's rules.
6. B's message never joins A's run. The reviewer never gets B's words as A's.
7. Removal during a running, queued and waiting run, and between claim and start.
8. Migration from a filled wave 2 database: counts, contents, indexes, and every old chat still opens.
9. Two simultaneous claims of one invite: one member, one account.
10. Kill the server during a space deletion; it finishes after restart.

## 7. Open questions

1. **May invited people use the server's own model key from `.env`?** Recommend no: only the install's owner (the first user), with a setting to share it. Otherwise one person's key pays for others. On upgrade, other existing users lose that fallback, so say so in the release note.
2. **Should connected tools still ask on Never ask?** Decided: yes, in every space that has or had a second person, unless the tool is on "Always allow". Otherwise B can steer A's accounts, also with a file, which carries no mark.
3. **May members run or resume someone else's routine?** Recommend only after taking it over, so it uses their own accounts.
4. **May any member delete a nano or wipe its computer?** Decided: only whoever hired it and the space's owners delete it. Any member may archive it or reset its computer, and the question says that it's for everyone.
5. **More than one owner?** Recommend yes, through "Make owner". Otherwise the last owner can only delete the space.
