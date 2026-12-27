# Choose where computers run

Settings, under Computers, says where every nano on the install has its computer: in Docker on this machine, which is the default and costs nothing extra, or at a provider. Only the first account sees that page. Until something is chosen there, the server's configuration decides.

| Place                  | Good for                                    | Sleeps after    | What it costs                                                   |
| ---------------------- | ------------------------------------------- | --------------- | --------------------------------------------------------------- |
| Docker on this machine | Your own computer or server                 | doesn't         | Nothing extra                                                   |
| [Railway](railway.md)  | When Nanocrew runs on Railway               | 5 idle minutes  | Nothing while it sleeps. Needs the Hobby or Pro plan            |
| [E2B](#e2b)            | A stronger wall, or a server without Docker | 10 idle minutes | While it's awake                                                |
| [Daytona](#daytona)    | The same                                    | 10 idle minutes | The whole machine while it's awake, and its disk while it isn't |

At a provider, each nano gets a virtual machine of its own, with its usual container inside. Falling asleep keeps its files but stops its programs. It wakes when the nano needs it. `SANDBOX_IMAGE` has to be one the provider can download, such as [the published ones](computers.md). `SANDBOX_MEMORY` and `SANDBOX_PROCESSES` count there too. Computers there have [internet access](computers.md#internet-access) unless you set `SANDBOX_NETWORK=none`.

The first time a computer starts, the image has to get there:

- Docker on this machine downloads it when Nanocrew starts, once for all nanos.
- On Railway, new computers [start from a disk that has it](railway.md#how-computers-start-fast).
- At E2B and Daytona, each new computer downloads it, which takes a few minutes for one with a browser. After that it's there, also when the computer slept.

## Move to another place

After a switch, nanos start with empty computers. The old ones are stopped but kept, so you can switch back.

**Bring files over** copies each workspace to the new computer, up to 5 GB each. It waits for nanos that are working, and never replaces a file: what would be in the way goes in a folder like `files-from-railway`. What was installed outside `/workspace` stays behind, and so does what the browser and tools are signed in to.

Remove the old computers on the same page when you don't need them. A provider may charge for them until then.

## E2B

Enter an API key from [E2B](https://e2b.dev) in Settings, under Computers. Connecting makes a template called `nanocrew-docker-1` in your E2B account, which takes a few minutes the first time. It stays there when you disconnect, and you can delete it once no nano has a computer at E2B.

E2B also pauses a machine that has been awake for an hour on the free plan, or a day on others, even in the middle of a command.

## Daytona

At [Daytona](https://www.daytona.io), make an API key that may write and delete sandboxes and snapshots, and enter it in Settings, under Computers. Connecting makes a snapshot called `nanocrew-docker-1` in your Daytona account, which can take a few minutes. It stays there when you disconnect, and you can delete it once no nano has a computer at Daytona.

Each machine has 2 processors, 4 GB of memory and a 10 GB disk. The tier of your account limits how many can be awake at once. Below tier 3, machines only reach the sites on [Daytona's list](https://www.daytona.io/docs/en/network-limits), also when `SANDBOX_NETWORK` gives nanos the internet.

## Another engine than Docker

One works if it comes with a `docker` command, like Podman with its `podman-docker` package. That was tried with Podman 4.9 as root, but not with rootless Podman.
