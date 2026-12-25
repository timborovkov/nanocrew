# How Nanocrew looks, and why

Read this before you build or change a screen. It describes what's there. Exact values are in [`resources/css/tokens.css`](resources/css/tokens.css), and the parts in `resources/js/components/`. When this page and the code differ, one of them is a bug.

## The idea

Nanocrew is a place to talk with teammates, so a chat looks like a messenger and not like a control panel. What people wrote stands out. What a nano did is there for whoever wants to look, in one quiet line.

- **Calm.** Warm greys, one orange, system fonts. The nanos' faces are the only picture on most screens.
- **One thing to do.** Each screen has at most one filled button, for what people came to do.
- **Space instead of lines.** Things belong together because they're close, not because there's a box round them.
- **Honest.** A screen says what's happening, what it costs and what went wrong, in plain words.

## Colours

Use them by role, with Tailwind's names, like `bg-card` or `text-muted-foreground`. Never write a raw value in a component. Then both themes work.

| Role                       | Light                | Dark                 | Use it for                                                                                                |
| -------------------------- | -------------------- | -------------------- | --------------------------------------------------------------------------------------------------------- |
| `background`, `foreground` | `#fefcfb`, `#201915` | `#13100e`, `#f0ece7` | The page and its text                                                                                     |
| `card`                     | `#f8f5f1`            | `#1c1815`            | A list or a row that stands apart from the page                                                           |
| `popover`                  | `#ffffff`            | `#221d1a`            | Menus and dialogs, over `overlay`                                                                         |
| `sidebar`                  | `#f8f6f4`            | `#1a1512`            | The list of nanos                                                                                         |
| `muted`, `accent`          | `#f1eeec`, `#eee9e6` | `#262220`, `#302b29` | Under the pointer, and what's chosen in a list                                                            |
| `muted-foreground`         | `#675d56`            | `#b0a8a0`            | Hints, times, what a nano did                                                                             |
| `faint-foreground`         | `#6d625b`            | `#a39992`            | Less than that, like the slashes in a path. No text is fainter                                            |
| `primary`                  | `#bd4419`            | `#ee7e51`            | The one main button, a switch or box that's on, and how far something is                                  |
| `secondary`                | `#e5e0dd`            | `#312d2a`            | Other buttons that need a surface                                                                         |
| `link`, `ring`             | `#a73b15`, `#cf5423` | `#f6996f`, `#e77140` | Links, and the ring round what has the focus                                                              |
| `destructive`              | `#a8032f`            | `#f98a8f`            | Errors, and what can't be undone                                                                          |
| `warning`                  | `#845800`            | `#eab358`            | What needs a look but isn't broken                                                                        |
| `status-working`           | `#166b57`            | `#6ac9ad`            | Busy or fine right now                                                                                    |
| `status-review`            | `#3e66b3`            | `#8eb1f1`            | Waiting for someone to look at it, only as the sign of a column                                           |
| `border`, `input`          | `#e3ddd7`, `#cec5be` | `#362f2b`, `#504540` | A line that has to be there, and the edge of a field                                                      |
| `chat-user`, `chat-nano`   | `#211d1b`, `#eceae8` | `#514c49`, `#282423` | Your bubbles, and a nano's                                                                                |
| `series-1` to `series-6`   | see the file         | see the file         | Charts, in this order, which works with a colour deficiency. Faint, the ground behind a person's initials |
| `code-…`                   | see the file         | see the file         | Code only                                                                                                 |

Colour never says something alone. A status also has a word or an icon.

## Type

System fonts, so it looks at home on each device and loads at once. `font-mono` is for code, paths and commands.

| Name            | Size and line | Use it for                                           |
| --------------- | ------------- | ---------------------------------------------------- |
| `text-heading1` | 28 / 34       | The title of a page someone reads, and of signing in |
| `text-heading2` | 20 / 26       | An empty screen's title, and the number on a card    |
| `text-heading3` | 16 / 22       | A screen's title in its bar, and a section           |
| `text-body-lg`  | 15 / 23       | The title of a panel                                 |
| `text-body`     | 14 / 20       | Everything else                                      |
| `text-body-sm`  | 13 / 18       | Hints and details                                    |
| `text-label`    | 12 / 16       | Times, small labels, code in a line                  |

Weight is `font-medium` for titles and names, and `font-semibold` for the two largest sizes. Numbers in a column get `tabular-nums`. No capitals for whole words, and no wider letters.

## Space, corners, lines

- **Space** goes by Tailwind's steps of 4 px. Usual are `gap-2` between things that belong together, `space-y-4` between fields, and `space-y-8` between sections. Screens have `p-5`, or `p-8` from 768 px.
- **Corners** come from `--radius`, 8 px. `rounded-lg` for buttons and fields, `rounded-xl` for cards and rows, `rounded-2xl` for bubbles. They're squarer than elsewhere, like the faces.
- **Lines** separate areas that scroll by themselves: the bar at the top, the sidebar, a panel. A list of rows can have one edge round it and a line between the rows. For all else, use space.
- **Shadows** only lift what floats, like a menu or a chart's hint.

## Motion

It shows where something came from, and is over in 100 to 200 ms. Menus and dialogs fade and grow a little, and a sheet slides in. A nano's face pulses while it works. Nothing moves just to be seen. With `prefers-reduced-motion`, nothing does: use `motion-safe:` for anything that repeats.

## Icons and faces

- Icons come from `lucide-react`: `size-4` in a button, `size-3.5` in a line of a chat. An icon alone only works for what everyone knows, like closing or copying, and always has an `aria-label`. Otherwise add a word.
- A nano's face is a `Glyph`: five by five squares, mirrored, the same each time for the same number. Its owner picks one of twelve faces and six colours. `GroupFace` shows several.
- The six colours belong to the faces. Don't use them for anything else, or people look for a nano that isn't there.
- A column and a priority on the board of tasks have signs of seven by seven squares, in `tasks/signs.tsx`. Their colours are the ones for a status. The empty board shows them too, instead of the logo.
- The logo comes from `resources/brand/`, in `components/Logo.tsx`: `Logo` where someone signs in, and `Mark` beside the name in the sidebar, on errors and on the first empty screen. Its orange is `fill-logo` (`--color-logo`), and nothing else has that colour. Never redraw it by hand: change the drawing there, and `bun run brand` makes the rest.
- Next to its nano's name a face is decoration, so it's hidden from screen readers. Don't use photos, drawings or emojis in its place.

## The parts, and when to use which

Look here before you make one. Controls are in `components/ui/`, the others beside it.

| You need                            | Use                                                                                          |
| ----------------------------------- | -------------------------------------------------------------------------------------------- |
| The main thing to do                | `Button`, once on a screen                                                                   |
| Something else to do                | `Button` with `variant="outline"` or `secondary`, or `ghost` in a bar or a row               |
| To delete something in a row        | `destructive-ghost`, which is quiet until pointed at                                         |
| A question before something happens | `ConfirmButton`. Its text says what will happen or be lost. Only what can't be undone is red |
| A field                             | `Field` round `Input`, `Textarea` or `Choice`. It ties the label, hint and error together    |
| One of a few                        | `Choice`. With two that are on and off, `SwitchField`, which also says what it does          |
| Several of a few                    | `Checkbox`                                                                                   |
| More things to do with one item     | `DropdownMenu` on a button with three dots                                                   |
| Something short to fill in          | `Dialog`                                                                                     |
| Something to look at beside a chat  | `SidePanel`. It covers the screen below 1024 px                                              |
| What went wrong                     | `Problem`, next to what caused it. It's read out at once                                     |
| A state in a word or two            | `Badge`                                                                                      |
| Something to copy                   | `CopyLine`                                                                                   |
| To show that it's loading           | `Skeleton` where the shape is known, `Spinner` in a button, `Progress` if you know how far   |
| A screen's bar                      | `PageHeader`, 56 px high, with the way back on a phone                                       |

### A chat

| Part           | What it's for                                                              |
| -------------- | -------------------------------------------------------------------------- |
| `Message`      | One message, its bubbles and its copy button                               |
| `ToolLine`     | One line for something done, which opens to show the rest                  |
| `ChatCard`     | Something that waits for its owner, or a page that was made                |
| `SubagentLine` | A subagent, what it does now, and how to stop it. It opens beside the chat |
| `Speaker`      | Whose words follow, where more than one nano talks                         |
| `Timeline`     | The part that scrolls                                                      |

When the words of a link name another site than the one it goes to, that one follows in `text-label`, in brackets (`SiteOf`).

The chat's column is 768 px wide at most, and a message 576 px, so lines stay readable. Your messages are dark and on the right, a nano's light and on the left. No shadows, and no colour beyond the faces, links, the main button, a status and code.

### A board

Cards in columns, for things that move from one state to the next.

- **A column has no frame and no ground of its own.** Above its cards are only a sign, its name and how many there are.
- **A card is one surface,** `bg-card`, or `bg-muted` in dark, without a border. It has a title of at most two lines, and below it only what isn't usual: a date, a priority, how much was said, and whose it is. What's done is quieter.
- **Columns are about 250 px wide,** always. When they don't fit, the board scrolls sideways. One that hardly matters can be folded to a narrow strip.
- **At 390 px there's one column at a time,** as wide as the screen. The signs and counts above it switch between them.
- **One filter is in the bar,** the one people use most, beside the search. The rest is in a menu with three dots.
- To add one, write in the column itself. Drag a card to move it, with a finger after a long press. A menu on each card moves it too, for the keyboard. Either way it's there at once, and a message at the bottom offers to undo it for ten seconds.

`lists/RecordBoard.tsx` is older and still has a box round each column. Don't copy it.

## Layouts

Build for 1280 px and 390 px, and look at both. Nothing may scroll sideways but a wide table or board, inside its own area.

| Layout           | At 1280 px                                                                         | At 390 px                                            |
| ---------------- | ---------------------------------------------------------------------------------- | ---------------------------------------------------- |
| `AppLayout`      | The sidebar, 288 px, beside a chat, and maybe a panel of 384 px                    | One of them at a time. The start page is the sidebar |
| `SettingsLayout` | The list of settings beside one column of at most 576 px                           | The list becomes tabs in a row, above the column     |
| `PageLayout`     | One thing over the whole screen, like a page, maybe with its nano's chat beside it | Only that one thing, with a way back                 |

The app also runs in a window of its own, up to the edges of a phone. What reaches an edge uses `app-bar`, `app-cover` or the `--safe-*` values, which keep clear of a notch and the bar at the bottom. What fills the screen uses `--visible`, which leaves out the keyboard. A line about the app itself goes in `AppNotice`, above everything, and never covers a page.

On a touch screen, everything to press is at least 40 px high (`pointer-coarse:`). What only shows under a mouse pointer has to be there without one, too.

## How texts sound

Like a helpful colleague who doesn't waste your time. Most people who read them aren't programmers.

- Say what happens and what to do next: "That key didn't work. Check it at your provider, and enter it again."
- Short sentences, common words, "you". British spelling, capitals only at the start: "Colour", "Web search", "Add provider".
- A nano is a "nano", never a bot, agent or assistant, and "it".
- Buttons say what they do: "Create and chat", "Delete page". Not "OK" or "Submit".
- A hint says what someone can't guess. If a label is enough, leave the hint out.
- An empty screen says what will be there and how to start.
- Write numbers with their unit, and what something costs, before someone agrees to it.
- No exclamation marks, no jokes in errors, no emojis.

## Accessibility

- Text has a contrast of at least 4.5:1 on every surface in the table above. Check a new colour on all of them, in both themes.
- Everything works with a keyboard, in the order it's on the screen. What has the focus shows a ring. Never remove it.
- What opens takes the focus, Escape closes it, and the focus goes back to where it was. The parts in `components/ui/` and `SidePanel` do that.
- Each field has a label that stays, also once something is in it. A placeholder isn't one.
- What changes by itself is announced (`role="status"`), and what went wrong at once (`role="alert"`).
- A screen has one `h1`, and lists are lists.

## What we don't do

This comes from a screen that had all of it and was thrown away.

- **Boxes in boxes.** A card in a column in a frame has three edges for one thing. Take away all but the innermost, or all of them.
- **A line round everything.** If all things have a border, none stands out. Start without, and add one where two things run into each other.
- **Five columns squeezed next to each other.** At 200 px, titles break after two words. Show fewer, let them scroll, or make it a list.
- **Form fields as a toolbar.** Five dropdowns above a list look like work to do. Show the one filter people use, and put the rest in a menu.
- **A filled accent where nothing is the main action.** Orange says "press this". A label, a chosen tab or a count isn't something to press. The orange `Badge` for new tools in `connections/ServerTools.tsx` still breaks this, so don't copy it.
- **Pictures with made-up filler.** "Task 1, Task 2, Lorem ipsum" hides what breaks. Try a screen with real sentences, a long title, a name with an accent, nothing at all, and more than fits. Use the same for pictures in the docs and in a pull request.

## Before you're done

- Both themes, at 1280 and 390 px, with little and with a lot in it
- With the keyboard only, and on a plain `http` address
- Compare it with the chat. Is it as calm?
