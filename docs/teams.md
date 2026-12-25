# Write to your nanos from Microsoft Teams

It works for people in one company on Microsoft 365. You need:

- someone who may register apps in Microsoft Entra ID, and an Azure subscription for the bot
- someone who manages Teams there and allows the app
- a Nanocrew that has a public `https` address in `APP_URL`

Whoever has the first account sets it up in Settings, under Messaging:

1. In [Microsoft Entra](https://entra.microsoft.com), under App registrations, register an app for accounts in your company only. It shows an application ID and a directory ID.
2. Under Certificates & secrets, add a client secret and copy its value. It runs out on the day you pick there.
3. In the [Azure portal](https://portal.azure.com), create an Azure Bot. Choose single tenant, and use the app you just registered. Under Channels, add Microsoft Teams.
4. Paste both IDs and the secret on the page in Nanocrew.
5. The page then shows a messaging endpoint. Paste it in the Azure Bot, under Configuration.
6. Download the Teams app from the page. In Teams, under Apps, Manage your apps, upload it. For the whole company, whoever manages Teams uploads it in the [admin center](https://admin.teams.microsoft.com) instead.

Then everyone on the install who's in that company links their own account on the same page, with a code.

- `switch` shows who can answer you there, and `switch` with a name picks that nano.
- `stop` stops what it's doing.
- `unlink` unlinks your account.

When a nano needs a yes or no, you get a link to the app. You can't answer that in Teams.

## Good to know

- What you and your nanos write goes through Microsoft's servers. Your company may keep it and be able to read it.
- Only people in the company you set it up for can link an account. Guests and people from elsewhere get no answer.
- You can send pictures, but no other files. Microsoft doesn't let bots that sign in with a client secret read those from March 2027 on. Send them in the app.
- What you forward counts as a stranger's words, so your nanos are more careful with it.
- Channels and group chats are left alone.
- When the client secret runs out, the page says so. Make a new one and paste all three again.
- It's for Microsoft's normal cloud, not the ones for governments or for China.
