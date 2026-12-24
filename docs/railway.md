# Run Nanocrew on Railway

[Railway](https://railway.com) services can't run Docker, so there each nano gets a [Railway Sandbox](https://docs.railway.com/sandboxes): a virtual machine of its own, with its usual container inside. It sleeps after 5 idle minutes, which costs nothing, and wakes when the nano needs it. This needs the Hobby or Pro plan, because on others Railway deletes idle sandboxes.

Give Nanocrew a project of its own. The token it needs can change everything in its environment. Nanos never get the token, and their sandboxes are kept off the project's private network.

## Set it up

1. Create a service from this repository. It builds the `Dockerfile`.
2. Attach a volume at `/app/storage`. The database, uploads and the key that protects saved provider keys are there, so without it every deploy starts from nothing. Set `APP_KEY` yourself if you'd rather keep that key elsewhere.
3. Set these variables on the service:

    ```sh
    APP_URL=https://${{RAILWAY_PUBLIC_DOMAIN}}
    TRUSTED_PROXIES=*
    # Something long and random that only you know. Without it, nobody can sign up.
    SIGN_UP_CODE=
    # Optional, for nanos with more tools and a browser.
    SANDBOX_IMAGE=ghcr.io/timborovkov/nanocrew-computer
    # Optional, to give nanos internet access, which the browser needs.
    SANDBOX_NETWORK=bridge
    SANDBOX_MEMORY=1g
    ```

4. In the project's settings, under Tokens, create a token for the service's environment. Add it to the service as `RAILWAY_SANDBOX_TOKEN`, or enter it in Settings, under Computers, once you've signed up. Nanos can chat without it, but have no computer.
5. Give the service a domain, and sign up with your `SIGN_UP_CODE`. The first account owns the install, and the code keeps strangers from getting there first.

For a [desktop](computers.md#a-desktop), use its image, memory and processes in step 3.

## Look after it

- Keep it at one replica, and don't turn on app sleeping: nanos work in the background.
- [Back it up](backups.md#on-railway) before you deploy a new version.
- A nano's files only exist in its sandbox. Deleting the sandbox in Railway deletes them.
- Programs a nano left running stop when its sandbox sleeps.

## A newer image

A nano keeps the version of `SANDBOX_IMAGE` its sandbox first downloaded. For a newer one, name it by its digest, like `ghcr.io/timborovkov/nanocrew-computer@sha256:…`. Every nano moves to it the next time its computer turns on, and files in `/workspace` are kept. Resetting a computer also gets a newer image, but deletes its files.
