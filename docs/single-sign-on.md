# Single sign-on

People can log in with an account they have already, at any provider with OpenID Connect: Google, Microsoft, Authentik, Keycloak and others. It's off until whoever set the server up connects one provider in Settings, under Server > Single sign-on. SAML isn't supported.

## Set it up

1. At the provider, make an app for a website (often called a web application or a confidential client).
2. Give it the return address that the page shows: `APP_URL` with `/login/sso/callback` at the end. It has to be exactly that, so when `APP_URL` changes, change it at the provider too. Google and Microsoft only take an `https://` address or `http://localhost`.
3. Enter the issuer address, client ID and client secret in Nanocrew.

| Provider  | Issuer address                                                                |
| --------- | ----------------------------------------------------------------------------- |
| Google    | `https://accounts.google.com`                                                 |
| Microsoft | `https://login.microsoftonline.com/TENANT-ID/v2.0`, with your own tenant's ID |
| Authentik | `https://auth.example.com/application/o/APP/`                                 |
| Keycloak  | `https://auth.example.com/realms/REALM`                                       |

Microsoft's addresses for all tenants, such as `common`, don't work. A provider on the internet needs `https://`. One in your home network may have a private address and plain `http://`, but then anyone who can read along in that network can log in as others.

## Who gets in

- Someone who has an account here logs in to it first, and then connects the provider in Settings, under Login. The same email address is never enough, because whoever has it at the provider may not be who made the account.
- Someone new needs an invite, an email address in one of the domains you enter, or a server where anyone may sign up ([`ALLOW_REGISTRATION`](configure.md#every-setting)). They get an account without a password, and can set one in Settings, under Login.
- A domain only counts when the provider vouches for the address. Most say so with `email_verified`. With Google it has to be a Workspace domain or `gmail.com`. Microsoft only does it if you add the optional claim `xms_edov` to the ID token of your app. Subdomains don't count, so enter each.

## Make it the only way

You can make it the only way to log in. Then passwords and passkeys log nobody in, whoever logged in another way is logged out, and everyone has to log in at the provider at least once a week. So someone you remove there is out here after a week at most. That only holds if nobody else can use your app at the provider: with Google, make it “Internal”, or people could connect a private account instead. Settings shows who is connected as whom. What they set up goes on, such as routines and messages from Telegram, so remove them from their spaces too.

## When something breaks

If the provider breaks, this lets passwords and passkeys work again, also while the server runs:

```sh
docker compose exec nanocrew nanocrew stop-requiring-sso
```

Browsers that were logged out because they came another way may be logged in again after that. If one is lost, log out everywhere else in Settings, under Login.

If someone gets a new account at the provider, theirs here still knows the old one. Disconnect them in Settings, under Server > Single sign-on. That logs them out everywhere, and they can connect again with their password.

People who never set a password or added a passkey can't log in without the provider, so set one for yourself. This gives anyone a new password, and logs them out everywhere:

```sh
docker compose exec nanocrew nanocrew reset-password ann@example.com
```

Before someone without a password changes how they log in, they show at the provider that it's still them. That only counts if the provider says when they signed in. Microsoft does once you add the optional claim `auth_time` to the ID token of your app. Google never says, and may only ask which account to use.
