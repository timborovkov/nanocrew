import { Link, router, usePage } from '@inertiajs/react';
import {
    BotIcon,
    ChevronRightIcon,
    PlugIcon,
    SmartphoneIcon,
    SparklesIcon,
    XIcon,
} from 'lucide-react';
import { useState } from 'react';

import InstallDialog from '@/components/install/InstallDialog';
import Problem from '@/components/Problem';
import { Button } from '@/components/ui/button';
import { Progress } from '@/components/ui/progress';
import { useSettled } from '@/lib/device-offers';
import { useInstall } from '@/lib/install';
import { inBackground, orSay } from '@/lib/saves';
import { TO_DO, toDo } from '@/lib/setup';
import type { SharedProps } from '@/lib/types';

const ICONS = {
    model: SparklesIcon,
    nano: BotIcon,
    app: PlugIcon,
    phone: SmartphoneIcon,
};

const row =
    'flex w-full items-center gap-2 rounded-lg px-2 py-1.5 text-left text-body outline-none hover:bg-accent focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset pointer-coarse:min-h-10';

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
            className="mx-2 mt-2 max-h-2/5 shrink-0 overflow-y-auto rounded-xl bg-background p-1 dark:bg-muted"
        >
            <div className="flex items-center gap-2 pl-2">
                <h2 id="setup" className="flex-1 truncate text-body-sm font-medium">
                    Finish setting up
                </h2>
                <span className="text-label text-muted-foreground tabular-nums">
                    {TO_DO - open.length} of {TO_DO}
                </span>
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
            <div className="px-2 pt-1 pb-2">
                <Progress
                    value={((TO_DO - open.length) / TO_DO) * 100}
                    aria-label="How much is set up"
                    className="h-1 bg-border"
                />
            </div>
            <Problem text={problem} className="px-2 pb-1" />
            <ul>
                {open.map(({ key, label, href }) => {
                    const Icon = ICONS[key];
                    const inside = (
                        <>
                            <Icon className="size-4 shrink-0 text-muted-foreground" />
                            <span className="min-w-0 flex-1 truncate">{label}</span>
                            <ChevronRightIcon className="size-4 shrink-0 text-muted-foreground" />
                        </>
                    );

                    return (
                        <li key={key}>
                            {href ? (
                                <Link href={href} className={row}>
                                    {inside}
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
                                    {inside}
                                </button>
                            )}
                        </li>
                    );
                })}
            </ul>
            <InstallDialog open={installing} onOpenChange={setInstalling} />
        </section>
    );
}
