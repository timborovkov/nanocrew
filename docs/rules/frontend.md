---
paths:
    - 'resources/js/**'
    - 'resources/css/**'
    - 'public/sw.js'
    - 'resources/views/**'
---

# Frontend

[DESIGN.md](../../DESIGN.md) says how screens look, which part to use when, and what we don't do. Read it before a new screen, and look at the result at 1280 and 390 px, in light and dark.

- Pages get their data as Inertia props and change it with Inertia visits. Don't add a client-side data store or `fetch` calls.
- Use `components/ui/` for controls, `Field` for labelled ones, `Choice` to pick one of a few and `Problem` for what went wrong. Start a missing one from shadcn/ui's Base UI version (`https://ui.shadcn.com/r/styles/base-nova/<name>.json`), with the first line the others have.
- Use the colours and text sizes from `resources/css/tokens.css`, never raw values, so both themes work. Text keeps a contrast of 4.5:1. A new text size also goes in `SIZES` in `lib/utils.ts`.
- What a chat shows is built from a few parts in `components/chat/`: `Message`, `ToolLine`, `ChatCard`, `Speaker` and `Timeline`. [DESIGN.md](../../DESIGN.md#a-chat) says what each is for. Anything new in a chat uses them, or says in `data-from` what it is, and `chat.css` sets the look and the space from that. Only people's messages are in a `bubble`. What a nano wrote is in `passage`s, on the page itself.
- Typing must never draw the chat again. Only what's in the message box uses `useMessage`, which changes with every key. What a chat is in uses `useOpenChat`, `useWords`, `addTo` and `answerWith` from `lib/message.ts`.
- What the server sends keeps its identity where it's the same as before (`lib/same.ts`), so `ChatLine` and the cards on the board, which are `memo`, are only drawn when theirs changed. Give those handlers that stay the same too. A long chat shows its latest lines first and the rest a few at a time while nobody types (`lib/gradually.ts`). Never leave a lot of drawing to a transition or a deferred value in a chat: each key and each word of a reply starts it again. What takes long to draw and can wait goes through `whenQuiet` in `lib/typing.ts`, because no letter shows up until it’s done. No rule in `chat.css` ends in `+ *` or `~ *`, or each new line has the whole chat styled again.
- What loads again by itself on an open page goes through `reloadUnsaved` in `lib/unsaved.ts`, never `router.reload`, or the browser saves the whole chat each time and typing stands still. For the same reason, don't read `Notification.permission` anywhere but in `lib/push.ts`.
- `lib/activity.ts` decides which lines show and which calls fold, in a nano's chat and in a group. Whatever failed, needs the owner, shows a page or hands work to others never folds.
- No shadows in a chat but the one under the message box, and no colour beyond the nano's own, links, a status, logos and code.
- A nano can have any colour. Only `tint` in `lib/colors.ts` turns it into shades, and `tinted` in `tokens.css` into roles, so text stays readable. Never use `nano.color` for anything else.
- A nano's face is always a `Face`. An uploaded one is drawn anew by `pictures::redraw_face`, and only its space gets to see it.
- Nothing on the page may change with each letter in the message box, not even an attribute. Extensions look through the page after every change, and then letters pile up. What needs the words reads them from the draft, or hears of them when typing pauses.
- Never prefetch a page. A nano may ask for an OK between the pointer on its row and the click, and nothing reads the older copy again. Its code is another matter: `lib/warm.ts` loads that of the main places while nothing else is going on.
- What `app.tsx` imports is in the first load of every page, also for whoever isn't signed in, and what `layouts/index.ts` imports in that of every other page. So `app.tsx` never imports a layout, and neither imports `lib/shown.ts`, `lib/tools.ts` or a chat's components, not even through another file in `lib/`. The chunks in `vite.config.ts` are few on purpose.
- `app.html` shows the sidebar's name and an empty page until the app runs. They have the places that `AppLayout`, `Sidebar` and the box in a chat give them, and nothing that may turn out not to be there. Which pages have no layout is in both `app.html` and `standsAlone` in `app.tsx`.
- A nano's colour (`tinted`) goes round its page, never round the sidebar or all of the app. All that inherits it is styled again when it changes, and a press shows nothing until that's done.
- `lib/theme.ts` gives the bar on top of the installed app the colour of the page under it. What can't use `tokens.css`, such as the page for no connection in `public/sw.js`, the manifest and `app.html`, repeats its values, and `logo.test.ts` compares them.
- What a page changes shows before the server has answered: a sent message (`outgoing` in `lib/drafts.ts`), a look, where someone is going (`lib/visiting.ts`). What's new in a chat moves in with `data-enter`, and `motion.css` has every movement.
- Code goes through `CodeText`, which gets the highlighter and the language only when they're needed. A new language is a line in `lib/highlighter.ts`. Code that waits for its owner's OK stays plain.
- Something that opens beside a chat is a panel: add it to `resources/js/panels/index.ts`, where `later` loads its code after the chat's. A settings page goes in `lib/settings.ts`, in a group that has others, and is made of `Setting`s. `Settings/Meetings` is a small example.
- React Doctor must report nothing. Never disable a rule, inline or in config. Fix the code.
- Who may use something is always a `NanoChoice`, folded, with all nanos on for anything new.
- Put logic in `lib/` with a `bun test` beside it.
- Many people open Nanocrew on a plain http address, where browsers have no `crypto.subtle`, `randomUUID` or clipboard. Try anything new there too, not only on localhost. Going back after someone else logged in is kept apart by `encrypt_history` where browsers can encrypt, and by `lib/goingBack.ts` everywhere else.
- `public/sw.js` caches nothing, so nobody sees an old version or someone else's things. It must work with pages of any version, because it takes over at once. Pages for people without an account (`/p` and `/guest`, `lib/outsiders.ts`) don't get it, nor Nanocrew's manifest. A guest's artifact and `Pages/App` have the artifact's own, from `app.html` and then `useOwnApp`, so no notification or share of ours goes to a window with one.
- What a phone shares stays with `public/sw.js` until `lib/share.ts` says that it's in a chat or not wanted, because any visit after a deploy loads the whole page. It's only for whoever was signed in when it came (`sharesAreFor`), and it adds to what waits, up to a limit. Any site can send something there too, so nothing goes in a message before people saw each share by itself on that page.
- A page that reads some of itself again only gets what it doesn't have (`lib/parts.ts`, and `leave_out_known_parts` on the server). It happens by itself for every partial reload, below everything that uses the props. Something long in a prop is only left out when it's the same text as before, so nothing that changes each time, such as the time of reading, belongs in an entry of a chat.
- All tabs share one connection to the feed, which `lib/feed.worker.ts` holds. Browsers only make about six to a server without HTTPS, so never add another that stays open in every tab. A guest's page has one of its own (`lib/guest-feed.ts`), and closes it while nobody sees the page.
- Another nano's work doesn't make a page read `OWN_PROPS` or `ACCOUNT_PROPS` in `lib/feed.ts` again. If what changes one of those is another nano's, take it out of there.
- A page that follows the feed gets nothing any more after a deploy. `lib/updates.ts` loads a chat again when nothing is going on in it, and only says so on other pages, so never reload one yourself.
- The number on the installed app's icon is `toApprove`. Open pages keep it right (`useBadge`), but never on `Pages/App`, which has another icon, and while none is open every notification brings it along (`waiting`, in `push::put`).
- On a phone, `lib/use-stack.ts` says what's on screen, and `app-screen.css` and `motion.css` do the rest by `data-shown`, `data-moves` and `data-held` on `.app-body`. A new page that's opened from the list goes in `isOverList`, and a new place in `tabOf`. Never move a page there for `popstate`, because the phone may have moved it already. What slides in there gets its entry in the browser's history as it's pressed (`lib/entries.ts`), because an iPhone shows the screen as it was then under a page that's pulled back. Nothing that all of a page inherits may change as it starts to move, nor its `display`, or the whole chat is styled again before the first step.
- What scrolls inside a page has `data-scroller`, or a finger on it can't pull the page away on a phone. A menu or a dialog is a sheet there by itself (`components/ui/sheet.tsx`), so give it no place or size for a phone.
- What covers a page on a phone has a `BackCloses`, so Android's Back closes that first. [DESIGN.md](../../DESIGN.md#layouts) says how to stay clear of a notch and the keyboard.
- A choice, a switch or a deletion shows at once with `optimistic`. What just happened out of sight goes to `say` in `lib/toasts.ts`, and so does a failed save without a place for a `Problem` (`orToast`).
- A refused save goes to its visit's `onError` or its form's `errors`, never to the page's `errors` prop. Saves that happen by themselves use `inBackground` and `inTurn` from `lib/saves.ts`.
