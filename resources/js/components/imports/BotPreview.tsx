import { useState } from 'react';
import type { ReactNode } from 'react';

import Tick from '@/components/imports/Tick';
import { Button } from '@/components/ui/button';
import {
    MAX_MEMORY,
    choose,
    memorySize,
    startOf,
    startedBy,
    whatItHas,
    count,
} from '@/lib/imports';
import type { Chosen, NewBot } from '@/lib/imports';
import { reveal } from '@/lib/reveal';

const BOX =
    'max-h-80 overflow-auto rounded-lg border p-3 text-body-sm break-words whitespace-pre-wrap outline-none focus-visible:ring-3 focus-visible:ring-ring/50';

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
    const { name, role, secrets } = bot;

    return (
        <li className="space-y-2 p-4">
            <Tick
                checked={isChosen}
                disabled={!isRead}
                onChange={(on) => onChange(choose(chosen, [bot.id], on))}
            >
                <span className="block font-medium">{reveal(name)}</span>
                <span className="block text-body-sm text-muted-foreground">
                    {role && `${reveal(role)} · `}
                    {whatItHas(bot)}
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
                        Something looked like a key or a password, and was left out of{' '}
                        {reveal(secrets.join(', '))}.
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
                        <Everything
                            bot={bot}
                            chosen={chosen}
                            disabled={!isChosen}
                            onChange={onChange}
                        />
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

interface EverythingProps {
    bot: NewBot;
    chosen: Chosen;
    disabled: boolean;
    onChange: (chosen: Chosen) => void;
}

function Everything({ bot, chosen, disabled, onChange }: EverythingProps) {
    const { memories, skills, routines, to_do: toDo, left_out: leftOut } = bot;
    const part = { chosen, disabled, onChange };

    return (
        <div className="space-y-5 pt-3">
            <Part title="Memory" ids={memories.map(({ id }) => id)} {...part}>
                {memorySize(bot, chosen) > MAX_MEMORY && (
                    <p className="text-body-sm text-warning">
                        A nano can remember up to {MAX_MEMORY.toLocaleString('en')} characters, so
                        the last ones won’t fit. Untick what it doesn’t need.
                    </p>
                )}
                <ul className="space-y-2">
                    {memories.map(({ id, text }) => (
                        <Item key={id} id={id} {...part}>
                            <span className="text-body-sm whitespace-pre-wrap">{reveal(text)}</span>
                        </Item>
                    ))}
                </ul>
            </Part>
            <Part title="Skills" ids={skills.map(({ id }) => id)} {...part}>
                <ul className="space-y-3">
                    {skills.map(({ id, name, description, steps }) => (
                        <Item
                            key={id}
                            id={id}
                            {...part}
                            more={<Text label={`Steps of ${name}`} show="Steps" text={steps} />}
                        >
                            <span className="block">{reveal(name)}</span>
                            <span className="block text-body-sm text-muted-foreground">
                                {reveal(description)}
                            </span>
                        </Item>
                    ))}
                </ul>
            </Part>
            <Part title="Routines" ids={routines.map(({ id }) => id)} {...part}>
                <p className="text-body-sm text-muted-foreground">All of them come over paused.</p>
                <ul className="space-y-3">
                    {routines.map((routine) => (
                        <Item
                            key={routine.id}
                            id={routine.id}
                            {...part}
                            more={
                                <>
                                    <Text
                                        label={`Instruction of ${reveal(routine.name)}`}
                                        show="Instruction"
                                        text={routine.instruction}
                                    />
                                    <Sentences items={routine.to_do} />
                                </>
                            }
                        >
                            <span className="block">{reveal(routine.name)}</span>
                            <span className="block text-body-sm text-muted-foreground">
                                {startedBy(routine)}
                                {routine.skills.length > 0 &&
                                    `. Uses ${reveal(routine.skills.join(', '))}`}
                            </span>
                        </Item>
                    ))}
                </ul>
            </Part>
            <Notes title="Left to set up" items={toDo} />
            <Notes title="Stays behind" items={leftOut} />
        </div>
    );
}

interface PartProps extends Omit<EverythingProps, 'bot'> {
    title: string;
    ids: string[];
    children: ReactNode;
}

/** One kind of thing it brings, with a box that ticks all of it. */
function Part({ title, ids, chosen, disabled, onChange, children }: PartProps) {
    if (ids.length === 0) {
        return null;
    }

    const ticked = ids.filter((id) => chosen.has(id)).length;

    return (
        <section aria-label={title} className="space-y-2">
            <h3>
                <Tick
                    checked={ticked === ids.length}
                    disabled={disabled}
                    onChange={(on) => onChange(choose(chosen, ids, on))}
                >
                    <span className="font-medium">{title}</span>{' '}
                    <span className="text-body-sm text-muted-foreground">
                        {ticked} of {ids.length}
                    </span>
                </Tick>
            </h3>
            <div className="space-y-2 pl-7">{children}</div>
        </section>
    );
}

interface ItemProps extends Omit<EverythingProps, 'bot'> {
    id: string;
    /** What's below it and doesn't tick it. */
    more?: ReactNode;
    children: ReactNode;
}

function Item({ id, chosen, disabled, onChange, more, children }: ItemProps) {
    return (
        <li className="space-y-1">
            <Tick
                checked={chosen.has(id)}
                disabled={disabled}
                onChange={(on) => onChange(choose(chosen, [id], on))}
            >
                {children}
            </Tick>
            {more && <div className="space-y-1 pl-7">{more}</div>}
        </li>
    );
}

/** A long text that opens. */
function Text({ label, show, text }: { label: string; show: string; text: string }) {
    return (
        <details>
            <summary
                aria-label={label}
                className="w-fit cursor-pointer rounded-md text-body-sm text-muted-foreground outline-none focus-visible:ring-3 focus-visible:ring-ring/50"
            >
                {show}
            </summary>
            <pre tabIndex={0} aria-label={label} className={`mt-1 font-sans ${BOX}`}>
                {reveal(text)}
            </pre>
        </details>
    );
}

function Notes({ title, items }: { title: string; items: string[] }) {
    if (items.length === 0) {
        return null;
    }

    return (
        <section aria-label={title} className="space-y-1.5">
            <h3 className="text-body font-medium">{title}</h3>
            <Sentences items={items} />
        </section>
    );
}

function Sentences({ items }: { items: string[] }) {
    return (
        <ul className="list-disc space-y-1 pl-4 text-body-sm wrap-anywhere empty:hidden">
            {items.map((item) => (
                <li key={item}>{reveal(item)}</li>
            ))}
        </ul>
    );
}
