---
paths:
    - 'src/actions/{lists,list_changes,list_files,page_lists,tasks,boards}.rs'
    - 'src/models/{list,list_block,task}.rs'
    - 'src/services/csv.rs'
    - 'src/ai/tools/{lists,tasks}.rs'
    - 'src/http/handlers/{list*,page_records,restored_records,restored_tasks,task*}.rs'
    - 'resources/js/components/{lists,tasks}/**'
    - 'resources/js/lib/{records,tasks,use-task-saves}.ts'
---

# Lists and tasks

## Lists

- A list (`models::List`, with `Record`s) belongs to a space, like pages do, and everyone there works with it. All reads and changes go through `actions::lists`, which checks each value (`Field::read`), the limits, and that whoever changes or deletes a record saw its latest `version`.
- Whatever is deleted from a list can come back for 30 days, all at once by the key it was deleted with (`Record::deleted_in`, one for each run or click). Nothing pushes it out sooner: a delete it leaves no room for is refused.
- An old value can't come back. So a request asks once it has changed or deleted more than 50 records that were there (`approvals::CHANGED_FREELY`). `Gate::check` counts that on the run, before anything happens, for all the nanos of the request together.
- `Answer::ForRequest` covers the rest of the same run for that tool and that list (`Run::yes_to_lists`). It ends once the run takes in another message (`list_changes::covered`) or its owner says no. One given without anything from outside in sight ends when there is. With it in sight, only deleting can be covered (`Standing::yes_can_cover`), never a change to a record.
- What a call would do to a list is put into words in one place, `list_changes::of`, for the card in the app, in Telegram and for the checking model. It marks what others wrote, and whoever shows it reveals hidden characters. It refuses a call that can't work before anyone is asked.
- The checking model gets every record too, or the owner looks: the nano chooses the order, so nothing may be left out at the end.
- What was shown is what a yes is for: the call only runs while the list's fields are still called the same (`Gate::fields_shown`), and records have a version for that.
- A page that shows a list only holds which one, which of its fields and what people may do there (`models::list_block`), by the ids of fields, which never get reused.
- What a browser sends is checked by `page_lists::allowed` against the page's newest version, never against what the browser says it shows. `page_lists::views` sends nothing the page doesn't name.
- Nothing on a page saves by itself: it takes someone's click or key. The fields and what people may do there guide them, and keep nothing from them: everyone in the space can open the list itself.
- What changes a list announces it (`lists::announce`), and an open page then reads only the blocks that list is in. A block names every list it reads in `reads`, the linked ones too.
- Nothing of a list is ever public. `page_links::open` puts `Block::Private` in place of every block that shows one, so a new kind of block that does needs its arm in `Block::list`.
- What a record says is its writer's own only if that person typed it, or a nano wrote it for them with nothing from outside in sight (`is_from_others`). Everything else counts as outside content for good: what someone else wrote or changed, and every imported file.
- A tool that shows any of that calls `Gate::saw_outside`, right after it found the list, because an error can say others' words too. Changing or deleting someone else's record counts as that as well, before the decision. That mark is why changing a list is `Reach::Keeps`: it asks only once something from outside is in sight or once it's many records, and a rule can allow it.
- Text on its way to a CSV file is a `csv::Cell::Text`, which no spreadsheet runs.

## Tasks

- A task (`models::Task`) belongs to a space, and everyone there works from the same board. All changes go through `actions::tasks`, which checks the limits and that whoever changes or deletes one saw its latest `version`, writes a line in its history and announces it. `actions::boards` reads what the page shows.
- Undoing a move (`tasks::take_back`) needs no version. It names the move, and only works while that's the task's last one. Moved back to a finished column, a task gets back whoever did it, also if they're gone.
- Text saved from the page never replaces one its writer hadn't seen when they pressed Save (`write` in `lib/use-task-saves.ts`). Moves go by what's on screen once it's their turn.
- Moving a task or naming who does it never starts anything, also when a nano does it.
- Nanos work on the board with the tools in `ai/tools/tasks.rs`. They never delete a task. Their changes are `Reach::Keeps`, like those of lists, and replacing a description counts towards `approvals::CHANGED_FREELY`, because the old one is gone.
- A tool that shows what a task says, or changes one, looks at every `Byline` of it and calls `Gate::saw_outside`, for a change before it's decided. A change names the task by its number and its title, since that's what its owner reads on the card.
- When someone leaves or a nano is deleted, their open tasks become free, and finished ones keep who did them.
- Each text of a task keeps a `Byline`: who wrote it, for whom, and whether others had a hand in it. Text that someone changed stays marked as from others, because part of it may still be theirs. Whatever gives a nano this text has to look at that (`Byline::is_from_others`).
