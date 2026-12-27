import type { ReactNode } from 'react';

import Tick from '@/components/imports/Tick';
import { MAX_MEMORY, choose, memorySize, startedBy } from '@/lib/imports';
import type { Chosen, NewBot } from '@/lib/imports';
import { reveal } from '@/lib/reveal';

const BOX =
    'max-h-80 overflow-auto rounded-lg border p-3 text-body-sm break-words whitespace-pre-wrap outline-none focus-visible:ring-3 focus-visible:ring-ring/50';

interface EverythingProps {
    bot: NewBot;
    chosen: Chosen;
    disabled?: boolean;
    /** Whether it's a nano from here, on its way out. */
    leaving?: boolean;
    onChange: (chosen: Chosen) => void;
}

/** What a bot brings, or a nano takes along, to pick from. */
export default function Everything({ bot, chosen, disabled, leaving, onChange }: EverythingProps) {
    const { memories, skills, routines, to_do: toDo, left_out: leftOut } = bot;
    const part = { chosen, disabled, onChange };

    return (
        <div className="space-y-5">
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
                    {skills.map(({ id, name, description, steps, to_do: tasks }) => (
                        <Item
                            key={id}
                            id={id}
                            {...part}
                            more={
                                <>
                                    <Text
                                        label={`Steps of ${reveal(name)}`}
                                        show="Steps"
                                        text={steps}
                                    />
                                    <Sentences items={tasks} />
                                </>
                            }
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
                <p className="text-body-sm text-muted-foreground">
                    {leaving
                        ? 'They’re paused until whoever gets the file turns them on.'
                        : 'All of them come over paused.'}
                </p>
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
            <Notes title={leaving ? 'Stays here' : 'Stays behind'} items={leftOut} />
        </div>
    );
}

interface PartProps extends Omit<EverythingProps, 'bot' | 'leaving'> {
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

interface ItemProps extends Omit<EverythingProps, 'bot' | 'leaving'> {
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
