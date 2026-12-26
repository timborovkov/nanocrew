# Run Nanocrew on Railway

[Railway](https://railway.com) services can't run Docker, so there each nano gets a [Railway Sandbox](https://docs.railway.com/sandboxes): a virtual machine of its own, with its usual container inside. It sleeps after 5 idle minutes, which costs nothing, and wakes when the nano needs it. This needs the Hobby or Pro plan, because on others Railway deletes idle sandboxes.

Give Nanocrew a project of its own. The token it needs can change everything in its environment. Nanos never get the token, and their sandboxes are kept off the project's private network.

## Set it up

[![Deploy on Railway](https://railway.com/button.svg)](https://railway.com/new/template/nanocrew)

This makes the service with its volume, a domain and a `SIGN_UP_CODE`. Then:

1. Copy `SIGN_UP_CODE` from the service's variables, open its domain and sign up with it. The first account owns the install.
2. In the project's settings, under Tokens, create a token for the service's environment. Add it to the service as `RAILWAY_SANDBOX_TOKEN` and deploy the change, or enter it in Nanocrew's Settings, under Computers. Nanos can chat without it, but have no computer.
3. [Connect a model](models.md) in Settings, under Models, and hire your first nano.

It builds what's on `main`, which can be newer than the latest release.

## Set it up by hand

1. Create a service from this repository. It builds the `Dockerfile` and starts right away. That first start doesn't matter, because nothing it saves is kept.
2. In the service's settings, under Networking, generate a domain.
3. Attach a volume at `/app/storage`. The database, uploads and the key that protects saved provider keys are there, so without it every deploy starts from nothing.
4. Set one variable on the service. `openssl rand -hex 16` makes a good `SIGN_UP_CODE`:

    ```sh
    # Something long and random that only you know. Without it, nobody can sign up.
    SIGN_UP_CODE=

    # Optional: no internet access for nanos' computers. Their browser needs it.
    # SANDBOX_NETWORK=none

    # Optional: the address people open, if it isn't the domain from step 2.
    # APP_URL=https://nanos.example.com

    # Optional: a key of your own for what's saved, instead of the one on the volume.
    # APP_KEY=
    ```

5. In the project's settings, under Tokens, create a token for the service's environment, and add it to the service as `RAILWAY_SANDBOX_TOKEN`. You can also enter it later in Nanocrew's Settings, under Computers. Nanos can chat without it, but have no computer.
6. Deploy the changes.
7. Open your domain, and sign up with your `SIGN_UP_CODE`. The first account owns the install, and the code keeps strangers from getting there first.
8. [Connect a model](models.md) in Settings, under Models, and hire your first nano.

[Computers](computers.md) says what they have, how to make them smaller, and what internet access and a desktop mean for you.

## Look after it

- Keep it at one replica, and don't turn on app sleeping: nanos work in the background.
- [Back it up](backups.md#on-railway) before you deploy a new version.
- A nano's files only exist in its sandbox. Deleting the sandbox in Railway deletes them.
- Programs a nano left running stop when its sandbox sleeps.

## How computers start fast

The image of nanos' computers is about 1.2 GB to download. So when Nanocrew starts, and whenever there's a new version of `SANDBOX_IMAGE`, it prepares a disk that has it already, and new computers start from that. For a few minutes this needs a sandbox of its own, called `nanocrew-prepares-…`, which no nano ever uses.

The disk is a checkpoint in the same environment, called `nanocrew-image-…`. Nanocrew deletes the ones it made and no longer needs, and leaves all others alone, also those of another Nanocrew in the same environment. If a disk can't be made or doesn't work, a new computer downloads the image itself. After three failures, Nanocrew stops trying until it restarts or there's a new image.

`RAILWAY_PREPARED_DISKS=false` turns this off and deletes every disk this Nanocrew made, also those of earlier images.

After `APP_KEY` changes, or once computers run in another place, Nanocrew no longer finds or deletes the disks it made here. Delete the old `nanocrew-image-…` checkpoints in Railway yourself, unless another Nanocrew in the same environment made them.

After `started a computer`, the log says how long each part of a start took, whether it used a prepared disk, and if not, why.

## A newer image

Nanos move to a newer version of `SANDBOX_IMAGE` by themselves, unless you named one version by its digest, with `@sha256:…` at the end. [Keep the image up to date](computers.md#keep-the-image-up-to-date) says how.
