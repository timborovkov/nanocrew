---
paths:
    - 'src/actions/{keychain,payment_cards,payments}.rs'
    - 'src/services/one_time_codes.rs'
    - 'src/services/sandbox/{signing_in,paying,hiding}.rs'
    - 'src/services/sandbox/*.js'
    - 'src/ai/tools/{keychain,payments}.rs'
    - 'src/models/{saved_login,payment,payment_card}.rs'
    - 'src/http/handlers/{saved_logins,given_logins,payment*}.rs'
    - 'resources/js/components/keychain/**'
    - 'resources/js/lib/{keychain,payments}.ts'
---

# The keychain and payment cards

## The keychain

- A `SavedLogin` is one person's, never the space's. `keychain::usable` is the one place that says which ones a nano can use, and only for the person it works for.
- What's secret in one never reaches a nano, a prop, a log or an error. It only leaves through `keychain::open`, for `Sandbox::sign_in`, whose errors are always our own words (`why_not`).
- It's only typed on its exact origin, in a field that hides it, in a form that stays there. `type_secret.js` checks that and types in one go, and the browser is asked to forget it in the same script on the computer, or a run that's stopped could leave it there.
- Nothing is typed where commands can reach the browser (`keeps_browser_apart`).
- Whether `sign_in` asks is up to the login (`SavedLogin::asks`), in every mode. The checking model never says yes to it, and no rule allows it for all logins. Only the login someone just gave a run (`Run::given_login`) goes without asking, for the rest of that run.
- A nano asks for a login with `request_login`, which goes to the owner in every mode (`Reach::WantsLogin`). What they enter goes from the card to `keychain::give` in the transaction that answers it, for that nano alone and only for the site on the card. It never goes into a message, a draft or a chat app, where the card is only a link.
- Another site needs the password again and drops the key for codes, or a copied session could have a nano type them on a site of its own.
- Nanos never solve or get around a CAPTCHA. That's what `request_takeover` is for.

## Payment cards

- A `PaymentCard` is one person's, never the space's, and `payment_cards::usable` is the one place that says which ones a nano can use, only for the person it works for. People and nanos see its name, brand and last four digits.
- Its number only leaves through `payment_cards::open`, for `Sandbox::pay`. The security code is never saved. Its owner enters it for one payment, and `SecurityCodes` keeps it in memory until then, so a restart loses it and nothing is typed.
- `pay` always goes to the owner, in every mode and for every chain (`Reach::Pays`). No rule, "Allow for this request" or checking model says yes to it, and no subagent has it. Only `Answer::Payment`, from `POST /nanos/{nano}/payments`, is a yes to it. Never let the usual approval or a chat app be one.
- The first payment at a site takes a `Confirmation` for `Purpose::Pay`.
- It's always alone in its step, and fills in the card and presses the button in one go. A page may charge from the first digit on, so a yes to the fields and another to the button would say something that isn't so.
- A yes is for one card as it was, and for one page: its address, title, text, controls and when it was loaded (`OpenPage::stands_for`). `Sandbox::pay` looks once more. Never compare less for pages that change by themselves. Those are for `request_takeover`.
- Only fields on the page itself get a card, over https, in a form that stays on that site. No frame does, because nothing we can ask here says whose frame it is.
- What the page says and what the nano says about a payment are shown apart, and neither as proof.
- A `Payment` is saved before anything is typed. One that's still `Began` once it's over is one nobody knows the end of. Never try one again by itself.
- After a payment, whatever uses that site's page asks in every mode for 30 days, and any page does for the rest of the chain (`payments::paid`), because a site can keep a card.
- The number can show on a page. So whatever comes from the browser goes through `services::sandbox::hiding`, pictures are refused while a number shows, nobody else sees the screen while it's typed, and the browser leaves a page that still shows it. A new way to read the browser needs the same.
- A backup leaves cards out, because it also has the key to them. Anything new with a card's details goes into `backups::leave_out_cards`.
- A refused form is kept in the session unless its field is in `dont_flash` (`src/app.rs`). A new field for a card goes there too.
- Never build anything that takes a card's number from a chat.
