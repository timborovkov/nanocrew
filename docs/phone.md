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

## An artifact as an app of its own

What a nano made can have its own icon beside Nanocrew's, such as a tracker you open every day. Open the artifact's menu, choose **Open as an app**, then **Add to Home Screen** or **Install as an app** in the menu there. It says what to press on your device. [What it's good for](using.md#use-an-artifact-like-an-app)

- **iPhone and iPad:** it works like adding Nanocrew, and both can be there. The artifact's app may ask you to log in once more.
- **Android and computers, without Nanocrew installed:** Chrome and Edge install it with its own name, icon and window. You can install Nanocrew afterwards.
- **Android and computers, with Nanocrew installed:** Chrome and Edge take everything at Nanocrew's address for a part of it, so they don't install a second app. On Android, **Create shortcut** in the browser's menu still puts the artifact's name and icon on your home screen, but it opens in the browser. For a window of its own, uninstall Nanocrew, add the artifact first, then install Nanocrew again. Nothing is lost by that.
- **Guests** use the button in the bar with their name. They should keep their link, because the app may ask for it once. If it was for one person and is used up, they need a new one.

The icon keeps the name it had when you added it. Remove and add it again after you rename the artifact, if your phone doesn't update it by itself. Without access to the artifact, the icon leads nowhere.

On Android, Chrome sends the name, the icon and the address of any app you install to Google, which makes the app from them. That goes for Nanocrew and for an artifact alike. It doesn't send what's in it.

## What the address has to be

- **`https://`:** everything works. [Run it on a server](server.md) says how to get it.
- **`http://` on your network:** an iPhone or iPad still puts it on the Home Screen. Android and computers don't install it as an app, and there are no notifications anywhere.
- **`localhost`:** it works on that computer, but no phone can open it.

## Share something with a nano

On Android, Nanocrew is in the share menu of other apps once it's installed. Share text, a link or files, then choose a chat. If you share more before you choose, you see each one and can remove it. The rest goes there together. It only fills in your message, and you send it yourself. Share while you're logged in: nothing is kept for whoever logs in next.

## Without a connection

Nanocrew needs your server. Without a connection it says so and keeps the text you typed, for you to send once it's back.
