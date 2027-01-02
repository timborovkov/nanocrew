# How Nanocrew looks, and why

Read this before you build or change a screen. It describes what's there. Exact values are in [`resources/css/tokens.css`](resources/css/tokens.css), and the parts in `resources/js/components/`. When this page and the code differ, one of them is a bug.

## The idea

Nanocrew is a place to talk with teammates, so a chat looks like a messenger and not like a control panel. What people wrote stands out. What a nano did is there for whoever wants to look, in one quiet line.

- **Each nano has a colour.** It's in the nano's face, and softly under what you say to it. The page itself is plain, white or nearly black, so the colour stands out and so does the text. It used to be over the whole page, and then nothing stood out.
- **Quick.** What someone does shows at once, before the server has answered, and moves to where it belongs.
- **One thing to do.** Each screen has at most one filled button, for what people came to do.
- **Space instead of lines.** Things belong together because they're close, not because there's a box round them.
- **Honest.** A screen says what's happening, what it costs and what went wrong, in plain words.

## The brand in the app

Nanocrew has one colour of its own, the light in the logo, `#ffc72e`. The website uses it a lot. The app hardly does, because here the colour belongs to the nanos.

- **Where Nanocrew speaks for itself, the light is on:** signing in, the welcome and the picture for links. That's `Logo`. By day the light falls through the doorway, and in the dark it's on in the small n.
- **Where a nano or someone's work is in sight, it's off:** the sidebar, errors and empty screens have `Mark`, in the colour of the text.
- **Icons are plain too,** in the browser tab, on a phone and in Teams. They're too small for the light.
- **Never a button, a status, a count or a text.** Yellow on white can't be read, and an amber `warning` would look like it.

## Colours

Use them by role, with Tailwind's names, like `bg-card` or `text-muted-foreground`. Never write a raw value in a component. Then both themes work.

| Role                        | Light                | Dark                 | Use it for                                                                                                |
| --------------------------- | -------------------- | -------------------- | --------------------------------------------------------------------------------------------------------- |
| `background`, `foreground`  | `#ffffff`, `#15171a` | `#0f1012`, `#f1f2f4` | The page and its text                                                                                     |
| `card`                      | `#f6f7f9`            | `#17191c`            | A list or a row that stands apart from the page                                                           |
| `popover`                   | `#ffffff`            | `#1d1f23`            | Menus and dialogs, over `overlay`, and where a message is written                                         |
| `sidebar`                   | `#f4f5f7`            | `#16181b`            | The list of nanos                                                                                         |
| `muted`, `accent`           | `#f0f1f4`, `#eaecef` | `#212428`, `#282b30` | Under the pointer, and what's chosen in a list                                                            |
| `muted-foreground`          | `#565c65`            | `#a7adb6`            | Hints, times, what a nano did                                                                             |
| `faint-foreground`          | `#5c626b`            | `#9ca2ac`            | Less than that, like the slashes in a path. No text is fainter                                            |
| `primary`                   | `#15171a`            | `#f1f2f4`            | The one main button, a switch or box that's on, and how far something is                                  |
| `secondary`                 | `#e6e8ec`            | `#2b2e34`            | Other buttons that need a surface                                                                         |
| `link`, `ring`              | `#3451c6`, `#6f7783` | `#a3b4ff`, `#8b93a0` | Links, and the ring round what has the focus                                                              |
| `destructive`               | `#a8032f`            | `#f98a8f`            | Errors, and what can't be undone                                                                          |
| `warning`                   | `#845800`            | `#eab358`            | What needs a look but isn't broken                                                                        |
| `status-working`            | `#166b57`            | `#6ac9ad`            | Busy or fine right now                                                                                    |
| `status-review`             | `#3e66b3`            | `#8eb1f1`            | Waiting for someone to look at it, only as the sign of a column                                           |
| `border`, `input`           | `#e2e4e8`, `#c9cdd4` | `#2a2d32`, `#40454d` | A line that has to be there, and the edge of a field                                                      |
| `chat-user`, `chat-nano`    | `#e6e8ec`, `#eff1f4` | `#2f333a`, `#22252a` | Under your words, and under code and what a tool did                                                      |
| `logo-tile`                 | `#ffffff`            | `#ffffff`            | Under the logo of another app                                                                             |
| `logo-doorway`, `logo-nano` | `#ffc72e`, `#15171a` | none, `#ffc72e`      | Our own logo, in `Logo`, and nothing else                                                                 |
| `series-1` to `series-6`    | see the file         | see the file         | Charts, in this order, which works with a colour deficiency. Faint, the ground behind a person's initials |
| `code-…`                    | see the file         | see the file         | Code only                                                                                                 |

### A nano's own colour

Someone can pick any colour for a nano. `tint` in `lib/colors.ts` takes only its hue and how strong it is, and makes two shades that are equally light for every colour, `--lite` and `--deep`. So text stays readable whichever they picked. `--deep` never fills anything but a face: a yellow that dark is mud. Your words are on a soft mix of a shade and the page.

- The class `tinted` gives `chat-user` and `ring` that colour, and leaves all other roles alone. `AppLayout` puts it round a nano's page, without the sidebar beside it, and the page for a new nano has it round its form. Components keep using the same names and need to know nothing about it.
- A group, the settings, lists and everything else that isn't one nano's stay grey. In a group only the faces have a colour.
- Menus and dialogs stay grey too.
- When you change a mix, check it with at least a dozen hues, and with a grey, in both themes.

Colour never says something alone. A status also has a word or an icon.

## Type

System fonts, so it looks at home on each device and loads at once. `font-mono` is for code, paths and commands.

| Name            | Size and line | Use it for                                                                             |
| --------------- | ------------- | -------------------------------------------------------------------------------------- |
| `text-title`    | 32 / 40       | The space, above the list of chats on a phone                                          |
| `text-heading1` | 28 / 34       | The title of a page someone reads, of signing in, and of a place in a phone's `TabBar` |
| `text-heading2` | 22 / 28       | An empty screen's title, and the number on a card                                      |
| `text-heading3` | 18 / 26       | A screen's title in its bar, and a section                                             |
| `text-body-lg`  | 17 / 28       | What's said in a chat, and the title of a panel                                        |
| `text-body`     | 15 / 22       | Everything else                                                                        |
| `text-body-sm`  | 14 / 20       | Hints and details                                                                      |
| `text-label`    | 13 / 18       | Times, small labels, code in a line                                                    |

Weight is `font-medium` for titles and names, and `font-semibold` for the two largest sizes. Numbers in a column get `tabular-nums`. No capitals for whole words, and no wider letters.

## Space, corners, lines

- **Space** goes by Tailwind's steps of 4 px. Usual are `gap-2` between things that belong together, `space-y-4` between fields, and `space-y-8` between sections. Screens have `p-5`, or `p-8` from 768 px.
- **Corners** come from `--radius`, 10 px. `rounded-lg` for buttons and fields, `rounded-xl` for cards and rows, `rounded-2xl` for cards in a chat, `rounded-3xl` for your messages, and `rounded-4xl` for the box where a message is written. A face or a logo has 28% of its size.
- **Lines** separate areas that scroll by themselves: the bar at the top, the sidebar, a panel. A list of rows can have one edge round it and a line between the rows, and a settings page has one between its sections. For all else, use space.
- **Shadows** only lift what floats, like a menu, a chart's hint or the message box (`shadow-box`).

## Motion

It shows where something came from, or that someone is at work. `resources/css/motion.css` has all of it.

- **What's new moves in, what was there stands still.** A sent message rises from the box it was written in, a reply grows from its nano's side. Both take 240 ms with `--spring`, which goes a little too far and settles. A chat that was just opened doesn't move.
- **Things glide between places.** The ground under the chosen row in the sidebar moves to the next one, and a panel slides in from its side, with `--glide`, in 200 to 220 ms.
- **A nano at work is alive.** Its face breathes and looks around, or its pattern keeps changing, and the step it's on shimmers. It stops when the work does.
- **What keeps moving costs nothing.** It only changes `translate`, `scale`, `rotate` or `opacity`, and inside a drawing `transform` with a `will-change`. Browsers move those by themselves. Anything else, like a background, is painted again with every frame, and then typing stutters for as long as a nano works.
- **Little is drawn again.** A key in the message box, a card in the hand or an update from the server only draws what changed. Nothing that changes often is an attribute of `html` or in a `:has()` on it, because then the browser works out the look of the whole page again.
- **Buttons give a little** when they're pressed, and a logo tilts under the pointer.
- **Never wait for a movement.** Everything can be used while it moves. Menus and dialogs take 75 to 150 ms, colours 100 ms, and nothing takes more than 240 ms. Only what goes on while a nano works is slower, and what covers most of a phone's screen: a sheet from its bottom takes 320 ms, and a whole screen 380 ms (`--push`), as in other apps there.
- **On a phone, a finger holds what it moves.** A chat slides in from the right the moment it's pressed, over the list, which goes along a little. A finger pulls it away again, and what it lets go of goes on from there. The pages for a new nano or group and for an import only go with the arrow, or a slip of the finger would lose what someone filled in. The rest is the phone's own: where it goes back by a gesture of its own, nothing of ours moves (`lib/use-stack.ts`).
- With `prefers-reduced-motion`, nothing moves. `app.css` sees to that for all of CSS. What JavaScript moves has to ask for itself.

### While something loads

- A page that takes longer than 250 ms makes room for the next one with `Loading`: the bar with the face and name of whoever it is, and the frame of the message box. A quicker one just appears, because a flash of grey is worse than nothing.
- Never draw messages or rows that may not come. The real ones have other sizes, so everything would jump. What isn't known stays empty, and a small spinner shows after another 350 ms (`LateSpinner`).
- A `Skeleton` is only for something whose size is known. It stands still and also comes late, because what blinks makes any wait feel longer.
- The sidebar and the colours change at once, also before that. `useVisiting` says where someone is going.
- The bar at the top is only for what someone changes or starts, and for pages without such a shape.

### Nothing waits for the server

- What someone changes shows at once, with `optimistic` on its visit, and goes back if the save fails. Then `Problem` says so beside it, or `orToast` where there's no place for that.
- Only what can't be undone asks first. Everything else happens, and a message at the bottom offers Undo for ten seconds, or as long as the pointer is on it. There's only ever one, and it never says what people can see anyway.

## Icons and faces

- Icons come from `lucide-react`: `size-4` in a button, `size-3.5` in a line of a chat. An icon alone only works for what everyone knows, like closing or copying, and always has an `aria-label`. Otherwise add a word.
- A nano's face is a `Face`: a picture its owner uploaded, one of twelve drawn characters (`Character`), or a pattern of five by five squares, the same each time for the same number. It's always on a tile in the nano's colour with round corners. `GroupFace` shows several.
- A character has three colours and no more: the light, the deep and the ink of its nano. A new one goes in `Character.tsx`, `lib/characters.ts` and `PICTURES` in `src/models/nano.rs`.
- A column and a priority on the board of tasks have signs of seven by seven squares, in `tasks/signs.tsx`. Their colours are the ones for a status. The empty board shows them too, instead of the logo.
- Next to its nano's name a face is decoration, so it's hidden from screen readers.
- Another app has its logo, in `AppLogo`, wherever it's named: in the list of apps, on a card and on the line of a tool. The files are in `public/apps/`, from [Simple Icons](https://simpleicons.org), [theSVG](https://thesvg.org) or the service itself. Every app in our list has one, also those people often connect through Composio, and any other gets its first letter. Name a file by our ID of the app, or else by Composio's, and add it to `lib/appLogos.ts`. A server's logo goes by its address, never by the name someone gave it, or a stranger's could pass for one people trust.
- Our logo comes from `resources/brand/`, in `components/Logo.tsx`: `Logo` where someone signs in, and `Mark` beside the name in the sidebar, on errors and on the first empty screen. `Logo` has the light on. `Mark` has the colour of the text, so it goes with every nano. Never redraw it by hand: change the drawing there, and `bun run brand` makes the rest.

## The parts, and when to use which

Look here before you make one. Controls are in `components/ui/`, the others beside it.

| You need                            | Use                                                                                                             |
| ----------------------------------- | --------------------------------------------------------------------------------------------------------------- |
| The main thing to do                | `Button`, once on a screen                                                                                      |
| Something else to do                | `Button` with `variant="outline"` or `secondary`, or `ghost` in a bar or a row                                  |
| To delete something in a row        | `destructive-ghost`, which is quiet until pointed at                                                            |
| A question before something happens | `ConfirmButton`. Its text says what will happen or be lost. Only what can't be undone is red                    |
| A field                             | `Field` round `Input`, `Textarea` or `Choice`. It ties the label, hint and error together                       |
| A key or password that's kept       | `SecretField`. With `saved`, it says that there is one, because nobody gets to see it again                     |
| One of a few                        | `Choice`. With two that are on and off, `SwitchField`, which also says what it does                             |
| A few ways to look at something     | `Segments`, all in sight                                                                                        |
| Several of a few                    | `Checkbox`                                                                                                      |
| More things to do with one item     | `DropdownMenu` on a button with three dots. On a phone it's a sheet from the bottom, by itself                  |
| Something short to fill in          | `Dialog`, also a sheet on a phone. With `isFull` it fills the screen there                                      |
| Something to look at beside a chat  | `SidePanel`. It covers the screen below 1024 px                                                                 |
| What went wrong                     | `Problem`, next to what caused it. It's read out at once                                                        |
| A state in a word or two            | `Badge`                                                                                                         |
| Something to copy                   | `CopyLine`                                                                                                      |
| To show that it's loading           | `Loading` for a page, `Skeleton` where the size is known, `Spinner` in a button, `Progress` if you know how far |
| What just happened, out of sight    | `say` in `lib/toasts.ts`, for one line at the bottom, with Undo if there is one                                 |
| A screen's bar                      | `PageHeader`, 56 px high, with the way back on a phone                                                          |
| A section of a settings page        | `Setting`: its title and what it's about, beside its controls. `Intro` says what the page is for                |
| Apps to pick from                   | `appGrid`, with tiles of one size, so names and logos line up                                                   |

### A chat

| Part           | What it's for                                                                      |
| -------------- | ---------------------------------------------------------------------------------- |
| `Message`      | One message, its parts and its copy button                                         |
| `ToolLine`     | One line for something done, which opens to show the rest                          |
| `ChatCard`     | Something that waits for its owner, an artifact or a pull request                  |
| `QuestionCard` | Something a nano asked, with answers to click. Closed, it shows which one it was   |
| `InquiryCard`  | What a connected service asks before it goes on. Its words are quoted as its own   |
| `SubagentLine` | A subagent, what it does now, and how to stop it. It opens beside the chat         |
| `CodingCards`  | A code workplace's agents, also those in line, with their logos and pull requests  |
| `Speaker`      | Whose words follow, where more than one nano talks                                 |
| `MessageQueue` | What waits for its turn, right above the message box, about four rows high at most |
| `Timeline`     | The part that scrolls                                                              |

The message box has a line for the text and, below it, one for the buttons, so the text has all the room there is. One round button sends, black like every main button. While a nano works there's Stop, and once there's something to send, Queue and Send now in words, because an arrow can't say which. On a phone, Stop is there again once the box is empty. The button with the slash opens the same list as typing `/`, and makes room once there's text. On a phone the box is one line until there's something in it, and the buttons that are only for a message come with its first letter. A command in that list goes in `commands` of `Composer`. What changes where a message goes or what becomes of it, such as Keep at it and Only for people, is a button that stays pressed, with a line above the words that says what it means.

The card of an artifact shows how it starts, except HTML, which only runs once someone opens it. While that artifact is open beside the chat, it's only its title and a line, so nothing is there twice.

When the words of a link name another site than the one it goes to, that one follows in `text-label`, in brackets (`SiteOf`).

The chat's column is 800 px wide at most, as wide as the message box, so what's left and right belongs together and lines stay readable. Your messages are on the right in a soft bubble of the nano's colour. Only people have bubbles.

What a nano says stands on the page itself, beside its face, whether it's a line or a long answer. With enough room beside the column, the face stands outside of it, so the words begin right above the edge of the message box. In bubbles, an answer was a pile of boxes, each with another width. `lib/passages.ts` cuts it into passages, so each can move into its place. What people can do with an answer is in the space below it, on the left where its words begin, and that space is always high enough for it. A finger rests on a message instead, whoever wrote it, and gets the same in a menu (`MessageMenu`), as in other apps for chats. So no buttons show there, except to pause and stop what's read aloud. Beside words someone selected with a mouse floats a small Reply (`SelectionReply`), and on a phone it's under the text that Select text opens. Each Reply starts a new part of the same message (`Replies`).

A message with answers reads as one text, while it's written and once it's sent: each quote is a thin line with small, quiet words (`chat-quote`), and the answer is right below it. No frames, icons or lines between the parts, and all of them the same distance apart. A name is only there where it isn't clear whose words those are (`namesIn`), and the button that takes a quote out shows under the pointer, or always on a phone.

On a phone there's no room for the face, except above a turn in a group.

A call that waits for an OK and the question about it are one card (`data-asks`). A text its owner may correct turns into a field on that card, below what the nano wrote, and the buttons become Send and Cancel (`EditCall`). What another nano said has a line on its left, like a quote.

In a group, a nano's name stands above its turn, close to its own words and well apart from what came before, so it's clear where one ends and the next begins.

A sent message shows at once (`JustSent`), and the server's copy takes its place without a jump. Until a nano has something to show, its face says that it's thinking. No shadows but the one under the message box, and no colour beyond the nano's own, links, a status, logos and code.

### A board

Cards in columns, for things that move from one state to the next.

- **A column has no frame and no ground of its own.** Above its cards are only a sign, its name and how many there are.
- **A card is one surface,** `bg-card`, or `bg-muted` in dark, without a border. It has a title of at most two lines, and below it only what isn't usual: a date, a priority, how much was said, and whose it is. What's done is quieter.
- **Columns are about 250 px wide,** always. When they don't fit, the board scrolls sideways. One that hardly matters can be folded to a narrow strip.
- **At 390 px there's one column at a time,** as wide as the screen. The signs and counts above it switch between them.
- **One filter is in the bar,** the one people use most, beside the search. The rest is in a menu with three dots.
- To add one, write in the column itself. Drag a card to move it, with a finger after a long press. A menu on each card moves it too, for the keyboard. Either way it's there at once, and a message at the bottom offers to undo it for ten seconds.

## Layouts

From 768 px, every page lies on a sheet with round corners, on the grey ground of the sidebar. On a phone it fills the screen. The bar of a chat has no line under it, because what scrolls there fades out.

Build for 1280 px and 390 px, and look at both. Nothing may scroll sideways but a wide table or board, inside its own area.

| Layout           | At 1280 px                                                                                  | At 390 px                                            |
| ---------------- | ------------------------------------------------------------------------------------------- | ---------------------------------------------------- |
| `AppLayout`      | The sidebar, 288 px, beside a sheet with a chat, and maybe a panel of 384 px, or a wide one | One of them at a time. The start page is the sidebar |
| `SettingsLayout` | The list of pages, beside one page of at most 1024 px                                       | The list is a page of its own, and each leads back   |
| `PageLayout`     | One thing over the whole screen, like a page, maybe with its nano's chat beside it          | Only that one thing, with a way back                 |

From 768 px the sidebar folds away, with the button in its top corner. While it's folded, the same button is at the start of each page's bar (`ShowSidebar`, in `PageHeader`), so a page without that bar needs it too. The browser remembers it.

In the sidebar, Approvals has a number beside its icon once something waits, in plain text, because a count isn't something to press. In a phone's `TabBar` there's no room beside it, so it's a badge on the icon. On that page, each card is just as its chat shows it, under the nano's face and name.

On a phone the list has the same ground as every page, up to the top edge, and room: rows of 72 px with a face of 52 px, 20 px at the sides, and the space as its title, without the logo.

A chat with something new since someone last looked has a dot at the end of its second line, before the pin, in `primary` like the badge in the `TabBar`. Its name is one step bolder, and its time and what it says are in the colour of the text instead of the muted one. A status keeps its own colour. The chat that's open never has it.

When a key or sign-in has to be replaced, a dot in `destructive` (`NeedsYou`) leads there: on the account in the sidebar and the `TabBar`, in its menu, and on the page in the list of settings. It goes away once that's done.

What someone pinned is on top, in the order they put it, with a little space below it instead of a title. Below that, the nano or group used last comes first. The pin is under the time of its row. With several, dragging a row moves it, with a finger after a long press, and so does the menu that its pin opens. On a touch screen only what's pinned has one. A pinned artifact is among them, with its nano's name on the second line. Its icon (`AppIcon`), one letter on a colour, is the one it has on a home screen. Pulling a row to the left shows Pin and Archive (`SwipeRow`), and resting a finger on it opens a menu with both, which has a button for screen readers. From six chats on there's a search, because a field above three rows would only be in the way.

The button beside it in the header (`TextSearchIcon`) is for what was said, in all chats of all spaces. It opens a page with one field and the messages below it (`pages/Search`), each with the face and name of its chat, when it was, and the words in bold. Its icon isn't the one of the field, which only looks at names. What someone typed there can go on to that page, in a row below what it found.

Once a nano has more than its main chat, the others are under its row (`SideChats`), one line each, beginning where its name does. Three of someone's own are in sight, the last used first, and so is each one that's open, is unread or needs them. The rest, those of other people and those nobody used for a week are behind "2 more". They have no face, no time and no preview. What one is up to, or who opened it, is a word at the end of its line. The nano's own row stays what it was and always opens the main chat. New chat, Rename and Delete are in the bar on top of a chat. A narrow bar has them in its "More" menu, because the chat's name needs the room.

The list only has nanos someone works with. What's archived is in the menu of the space (`SpaceMenu`), which opens `ArchivedNanos`, with a search of its own from six on, and a search finds it too, below the others.

The sidebar is for chats, so they begin right under the search. All other places are in one row at its bottom, the `Dock`: an icon over a word for each, and last whoever is logged in, with a menu for their apps, their settings and the way out. It's for places people come back to all the time, and has room for four. What they set up once, like apps, goes in that menu or in the settings, and any other new place in a page that's there. What's left to set up is a card above it.

On a phone that row is the `TabBar`, with Chats, Tasks, Approvals and You, which is the settings with the way out below them. It stays where it is on all of these pages, so they have no way back in their bar. Only what's opened from a chat or the list covers it. `lib/screens.ts` says which page is which.

The settings are one list, where every page is in sight with an icon. Its groups say who or what something is for: you, your nanos, what they can use, the space or the whole install. A group has at least two pages, because a title above a single one says the same thing twice. Something new goes on a page that's there, as a `Setting`. Only what fits in none gets a page. From 1024 px the list is beside the page, and below that it's a page of its own.

A settings page has its title once, an `Intro`, and a `Setting` for each thing. Where there's room, what a `Setting` is about is on the left and its controls on the right. It goes by the width of the page, not the screen (`@3xl/settings`), because the sidebar takes some of that. A page inside another, such as one skill, begins with `BackTo`, which hides where the bar at the top leads back already.

A wide panel (`SidePanel` with `wide`) is for something to read or work on, like an artifact, a file from the chat or what a pull request changes, and takes 55 % of the room beside the sidebar. Its bar has the title and one line under it, a few buttons, and a menu with the rest. On a phone the title comes first, so all but the menu and the way out goes in there.

The app also runs in a window of its own, up to the edges of a phone. What reaches an edge uses `app-bar`, `app-cover` or the `--safe-*` values, which keep clear of a notch and the bar at the bottom. What fills the screen uses `--visible`, which leaves out the keyboard. An artifact that's open as an app has one thin bar of ours, with its title and a menu, and nothing else beside it. In a window of its own, the bar has no way back. A line about the app itself goes in `AppNotice`, above everything, and never covers a page.

On a computer the app can go without the system's bar on top, so the window's own buttons lie on it. The sheet starts below them, and the ground beside them moves the window. `app-screen.css` sees to that with `--safe-top` too.

The screen itself never scrolls or pulls past its end: a finger at the end of what scrolls stays there, as in an app rather than a web page. Each part of the page scrolls by itself. On a phone a keyboard lays over the page rather than making it small, so `useKeyboard` keeps the bar on top clear of it and follows the field someone types in. While it's open, a drag that scrolls nothing moves nothing (`lib/still.ts`).

It should feel like an app, not like a web page. `app.css` sees to that for everything at once: what a finger presses dims right away, a double tap never zooms, and what's in a `nav` can't be selected or dragged away.

On a touch screen, everything to press is at least 40 px high (`pointer-coarse:`). What only shows under a mouse pointer has to be there without one, too, or in a menu after a long press, which also needs a button for screen readers.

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
- Everything works with a keyboard, in the order it's on the screen. What has the focus shows a ring, but only to whoever moves with the keyboard: after a click there is none (`focus-visible`, never `focus:ring`). A field someone writes in only gets a stronger border. Never remove the ring itself.
- What opens takes the focus, Escape closes it, and the focus goes back to where it was. The parts in `components/ui/` and `SidePanel` do that. For a form that takes the place of what opened it, use `takeFocus` and `replace` from `lib/focus.ts`.
- Each field has a label that stays, also once something is in it. A placeholder isn't one.
- What changes by itself is announced (`role="status"`), and what went wrong at once (`role="alert"`).
- A screen has one `h1`, and lists are lists.

## What we don't do

This comes from a screen that had all of it and was thrown away.

- **Boxes in boxes.** A card in a column in a frame has three edges for one thing. Take away all but the innermost, or all of them.
- **A line round everything.** If all things have a border, none stands out. Start without, and add one where two things run into each other.
- **Five columns squeezed next to each other.** At 200 px, titles break after two words. Show fewer, let them scroll, or make it a list.
- **Form fields as a toolbar.** Five dropdowns above a list look like work to do. Show the one filter people use, and put the rest in a menu.
- **A filled accent where nothing is the main action.** Black says "press this". A label, a chosen tab or a count isn't something to press.
- **Pictures with made-up filler.** "Task 1, Task 2, Lorem ipsum" hides what breaks. Try a screen with real sentences, a long title, a name with an accent, nothing at all, and more than fits. Use the same for pictures in the docs and in a pull request.

## Before you're done

- Both themes, at 1280 and 390 px, with little and with a lot in it
- With the keyboard only, and on a plain `http` address
- On a nano's page: with a yellow, a blue and a grey nano
- Compare it with the chat. Is it as calm?
