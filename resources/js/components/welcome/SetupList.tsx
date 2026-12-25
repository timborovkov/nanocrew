import { Link, router, usePage } from '@inertiajs/react';
import { ChevronRightIcon, XIcon } from 'lucide-react';
import { useState } from 'react';

import InstallDialog from '@/components/install/InstallDialog';
import Problem from '@/components/Problem';
import { Button } from '@/components/ui/button';
import { useSettled } from '@/lib/device-offers';
import { useInstall } from '@/lib/install';
import { inBackground, orSay } from '@/lib/saves';
import { toDo } from '@/lib/setup';
import type { SharedProps } from '@/lib/types';

const row =
    'flex w-full items-center gap-2 rounded-lg px-3 py-1.5 text-left text-body text-muted-foreground outline-none hover:bg-sidebar-accent hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset pointer-coarse:min-h-10';

/** What someone skipped when they were welcomed, until it's done or they put it away. */
export default function SetupList() {
    const { setup } = usePage<SharedProps>().props;
    const [installing, setInstalling] = useState(false);
    const [problem, setProblem] = useState<string>();
    const way = useInstall();
    // A browser can't tell what's on a phone, so it counts once they've seen how...
    const [isSeen, seen] = useSettled('phone-guide');
    const isDone = (isSeen && !installing) || way === 'installed' || way === 'added';
    const open = setup ? toDo(setup, isDone) : [];

    if (open.length === 0) {
        return null;
    }

    function putAway() {
        setProblem(undefined);
        router.delete('/setup', {
            ...inBackground,
            optimistic: () => ({ setup: null }),
            ...orSay(setProblem),
        });
    }

    return (
        <section
            aria-labelledby="setup"
            // On a low window it scrolls, so the chats keep most of the room...
            className="mx-2 mt-2 max-h-2/5 shrink-0 overflow-y-auto"
        >
            <div className="flex items-center justify-between pl-3">
                <h2 id="setup" className="text-body-sm font-medium">
                    Finish setting up
                </h2>
                <Button
                    variant="ghost"
                    size="icon-sm"
                    aria-label="Put this list away"
                    className="text-muted-foreground"
                    onClick={putAway}
                >
                    <XIcon />
                </Button>
            </div>
            <Problem text={problem} className="px-3 pb-1" />
            <ul>
                {open.map(({ label, href }) => (
                    <li key={label}>
                        {href ? (
                            <Link href={href} className={row}>
                                <span className="flex-1">{label}</span>
                                <ChevronRightIcon className="size-4" />
                            </Link>
                        ) : (
                            <button
                                type="button"
                                className={row}
                                onClick={() => {
                                    setInstalling(true);
                                    seen();
                                }}
                            >
                                <span className="flex-1">{label}</span>
                                <ChevronRightIcon className="size-4" />
                            </button>
                        )}
                    </li>
                ))}
            </ul>
            <InstallDialog open={installing} onOpenChange={setInstalling} />
        </section>
    );
}
