# Nanocrew on your phone and computer

Install Nanocrew from your browser, and it gets an icon and opens in a window of its own. There's no app store: the app is your own Nanocrew.

Settings, under General, says how to do it on the device you're using. On a computer it also shows a QR code that opens Nanocrew on your phone. The code only has the address, so you log in on the phone. Once a nano has answered you, Nanocrew also offers this by itself, once in each browser.

- **iPhone and iPad:** in Safari, tap the button with three dots, then Share, then Add to Home Screen. Leave Open as Web App on. Before iOS 26, and with some layouts of Safari, Share is there right away. Chrome and Firefox have Add to Home Screen under Share too. The app doesn't share the browser's login, so you log in once more. A [passkey](security.md) makes that quick.
- **Android:** Chrome, Edge and Samsung Internet often have an Install button for it in Settings. Otherwise it's in the browser's menu.
- **Computer:** Chrome and Edge install it from the address bar, and Firefox does on Windows. In Safari on macOS Sonoma or newer, choose File, then Add to Dock.

A page that opened inside another app, such as Instagram or Slack, can't be installed. Open it in your browser first.

When you first open the installed app, it offers to turn on [notifications](notifications.md). On an iPhone or iPad they only work there, from iOS 16.4 on.

The app's icon shows how many approvals wait for you, where your device can do that. On an iPhone or iPad, that takes notifications as well. While the app is closed, the number only changes with the next notification.

In Chrome and Edge on a computer, you can hide the bar on top of the app's window: click the small arrow in it, beside the window's buttons.

## What the address has to be

- **`https://`:** everything works. [Run it on a server](server.md) says how to get it.
- **`http://` on your network:** an iPhone or iPad still puts it on the Home Screen. Android and computers don't install it as an app, and there are no notifications anywhere.
- **`localhost`:** it works on that computer, but no phone can open it.

## Share something with a nano

On Android, Nanocrew is in the share menu of other apps once it's installed. Share text, a link or files, then choose a chat. If you share more before you choose, you see each one and can remove it. The rest goes there together. It only fills in your message, and you send it yourself. Share while you're logged in: nothing is kept for whoever logs in next.

## Without a connection

Nanocrew needs your server. Without a connection it says so and keeps the text you typed, for you to send once it's back.
