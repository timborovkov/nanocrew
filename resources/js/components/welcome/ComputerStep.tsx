import { Deferred, Link, router } from '@inertiajs/react';
import { CheckIcon, TriangleAlertIcon } from 'lucide-react';
import { useState } from 'react';

import CopyLine from '@/components/CopyLine';
import { Button } from '@/components/ui/button';
import { Skeleton } from '@/components/ui/skeleton';
import WelcomeStep from '@/components/welcome/WelcomeStep';
import { SERVER_GUIDE, isOnlyHere } from '@/lib/install';
import type { ComputerCheck, WelcomeProps } from '@/lib/setup';

/** Tells whoever runs the install whether nanos' computers work. It changes nothing. */
export default function ComputerStep({ step, steps, computer }: WelcomeProps) {
    return (
        <WelcomeStep
            step={step}
            steps={steps}
            title="Your nanos’ computers"
            about={
                <p>
                    Each nano gets a small computer of its own, where it runs commands and keeps
                    files. Here’s how that looks on this install.
                </p>
            }
            done={computer?.works ?? true}
        >
            <Deferred
                data="computer"
                fallback={<Checking />}
                rescue={<Unknown text="The check didn’t come back." />}
            >
                {computer && <Result computer={computer} />}
            </Deferred>
        </WelcomeStep>
    );
}

function Checking() {
    return (
        <div className="space-y-3">
            <p role="status" className="text-body text-muted-foreground">
                Checking if they work
            </p>
            <Skeleton className="h-16 w-full" />
        </div>
    );
}

function Unknown({ text }: { text: string }) {
    const [checking, setChecking] = useState(false);

    return (
        <div className="space-y-4">
            <p role="alert" className="flex gap-2 text-body">
                <TriangleAlertIcon className="mt-0.75 size-4 shrink-0 text-warning" />
                <span className="min-w-0 wrap-anywhere">{text}</span>
            </p>
            <div className="flex flex-wrap gap-2">
                <Button
                    size="lg"
                    disabled={checking}
                    onClick={() =>
                        router.reload({
                            only: ['computer'],
                            onStart: () => setChecking(true),
                            onFinish: () => setChecking(false),
                        })
                    }
                >
                    {checking ? 'Checking' : 'Check again'}
                </Button>
            </div>
            <p className="text-body-sm text-muted-foreground">
                You can go on without this. Nanos can chat, but not run commands or work with files
                until it works. They can also have their computers{' '}
                <Link href="/settings/computers" className="text-link hover:underline">
                    somewhere else
                </Link>
                .
            </p>
        </div>
    );
}

function Result({ computer }: { computer: ComputerCheck }) {
    const { place, works, problem, has_internet, is_here } = computer;

    if (!works) {
        return <Unknown text={problem ?? 'They don’t work yet.'} />;
    }

    return (
        <div className="space-y-6">
            <p role="status" className="flex items-center gap-2 text-body text-status-working">
                <CheckIcon className="size-4 shrink-0" />
                <span>
                    {is_here ? 'Docker answers on this machine' : `${place} answers`}, so nanos can
                    have them.
                </span>
            </p>
            <p className="text-body text-muted-foreground">
                No computer was started for this. The first one can take a few minutes, because it
                may have to be downloaded.
            </p>
            <section aria-labelledby="internet" className="space-y-2">
                <h2 id="internet" className="text-body-lg font-medium">
                    {has_internet ? 'They have internet access' : 'They’re offline, on purpose'}
                </h2>
                <p className="text-body text-muted-foreground">
                    {has_internet
                        ? 'So nanos can install tools and use a web browser there. SANDBOX_NETWORK=none in the server’s settings turns it off.'
                        : 'That’s the safest way to start. Nanos can still search the web and read pages, because Nanocrew does that for them. They only need internet access to install tools and to use a web browser.'}
                </p>
                {!has_internet && is_here && <TurnOn />}
            </section>
        </div>
    );
}

function TurnOn() {
    return (
        <details className="text-body">
            <summary className="w-fit cursor-pointer rounded-sm py-1 text-link outline-none hover:underline focus-visible:ring-2 focus-visible:ring-ring pointer-coarse:py-2.5">
                How to turn it on
            </summary>
            {isOnlyHere(window.location.hostname) ? (
                <div className="mt-2 space-y-4">
                    <p>
                        Only do this on your own computer. Nanos can then also reach this machine
                        and everything on its network. <Guide />
                    </p>
                    <CopyLine
                        label="Add to the file .env beside compose.yaml"
                        text="SANDBOX_NETWORK=bridge"
                    />
                    <CopyLine
                        label="Then run this there"
                        text="docker compose up --detach --wait"
                    />
                </div>
            ) : (
                <p className="mt-2">
                    Without a firewall, nanos could then also reach this server and its network.{' '}
                    <Guide />
                </p>
            )}
        </details>
    );
}

/** A server needs a network of its own for them, so there's nothing to copy for one here. */
function Guide() {
    return (
        <>
            For a server, follow{' '}
            <a
                href={SERVER_GUIDE}
                target="_blank"
                rel="noreferrer"
                className="text-link hover:underline"
            >
                Run it on a server
            </a>
            , which blocks that first.
        </>
    );
}
