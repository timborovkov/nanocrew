import { useState } from 'react';

import Face from '@/components/Face';
import Everything from '@/components/imports/Everything';
import Tick from '@/components/imports/Tick';
import { Button } from '@/components/ui/button';
import { choose, count, startOf, whatItHas } from '@/lib/imports';
import type { Chosen, NewBot } from '@/lib/imports';
import { reveal } from '@/lib/reveal';

interface Props {
    bot: NewBot;
    isHere: boolean;
    /** Whether all of its instructions were on the page. */
    isRead: boolean;
    chosen: Chosen;
    onRead: () => void;
    onChange: (chosen: Chosen) => void;
}

/** A bot from another app, with everything it would bring. */
export default function BotPreview({ bot, isHere, isRead, chosen, onRead, onChange }: Props) {
    const [open, setOpen] = useState(false);
    const isChosen = chosen.has(bot.id);
    const { name, role, introduction, look, secrets } = bot;

    return (
        <li className="space-y-2 p-4">
            <Tick
                checked={isChosen}
                disabled={!isRead}
                onChange={(on) => onChange(choose(chosen, [bot.id], on))}
            >
                <span className="flex items-start gap-3">
                    {look && <Face nano={look} />}
                    <span className="min-w-0 flex-1">
                        <span className="block font-medium">{reveal(name)}</span>
                        <span className="block text-body-sm text-muted-foreground">
                            {role && `${reveal(role)} · `}
                            {whatItHas(bot)}
                        </span>
                    </span>
                </span>
            </Tick>
            <div className="space-y-2 pl-7">
                {isHere && (
                    <p className="text-body-sm text-muted-foreground">
                        A nano with this name and these instructions is here already. Tick it to
                        make another one.
                    </p>
                )}
                {secrets.length > 0 && (
                    <p className="text-body-sm wrap-anywhere text-warning">
                        Left out what looked like {reveal(secrets.join(', '))}.
                    </p>
                )}
                {introduction && (
                    <p className="text-body-sm wrap-anywhere text-muted-foreground">
                        Other nanos will read this about it: {reveal(introduction)}
                    </p>
                )}
                <Instructions bot={bot} isRead={isRead} onRead={onRead} />
                <details onToggle={(event) => setOpen(event.currentTarget.open)}>
                    <summary
                        aria-label={`See everything in ${reveal(name)}`}
                        className="w-fit cursor-pointer rounded-md py-1 text-body-sm outline-none focus-visible:ring-3 focus-visible:ring-ring/50"
                    >
                        See everything
                    </summary>
                    {/* There can be thousands of these, so only those someone looks at... */}
                    {open && (
                        <div className="pt-3">
                            <Everything
                                bot={bot}
                                chosen={chosen}
                                disabled={!isChosen}
                                onChange={onChange}
                            />
                        </div>
                    )}
                </details>
            </div>
        </li>
    );
}

interface InstructionsProps {
    bot: NewBot;
    isRead: boolean;
    onRead: () => void;
}

/** They count as their importer's own words from then on, so nothing of them may be missed. */
function Instructions({ bot: { name, job }, isRead, onRead }: InstructionsProps) {
    const start = isRead ? undefined : startOf(job);

    if (!job) {
        return (
            <p className="text-body-sm text-muted-foreground">
                It has no instructions. You can write them later.
            </p>
        );
    }

    return (
        <section aria-label={`Instructions of ${reveal(name)}`} className="space-y-1.5">
            <p className="text-body-sm text-muted-foreground">
                Instructions, {count([...job].length, 'character', 'characters')}
            </p>
            {/* Without a box that scrolls, where the end could go unseen... */}
            <p
                tabIndex={-1}
                ref={isRead && startOf(job) ? focus : undefined}
                className="rounded-lg border p-3 text-body-sm wrap-anywhere whitespace-pre-wrap outline-none"
            >
                {start === undefined ? reveal(job) : `${reveal(start)}…`}
            </p>
            {start !== undefined && (
                <div className="space-y-1.5">
                    <Button
                        variant="secondary"
                        aria-label={`Show all instructions of ${reveal(name)}`}
                        onClick={onRead}
                    >
                        Show all
                    </Button>
                    <p className="text-body-sm text-muted-foreground">
                        You can tick it once you’ve opened all of its instructions, because they
                        count as yours.
                    </p>
                </div>
            )}
        </section>
    );
}

/** The button that opened them is gone. */
function focus(text: HTMLElement | null) {
    text?.focus();
}
