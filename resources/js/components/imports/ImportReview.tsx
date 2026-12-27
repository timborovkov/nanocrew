import { useHttp, usePage } from '@inertiajs/react';
import { useState } from 'react';

import BotPreview from '@/components/imports/BotPreview';
import Tick from '@/components/imports/Tick';
import Problem from '@/components/Problem';
import LeftOut from '@/components/skills/LeftOut';
import { Button } from '@/components/ui/button';
import {
    choose,
    chooseAll,
    count,
    explainFailure,
    listChosen,
    readAlready,
    whyNoGroup,
} from '@/lib/imports';
import type { Chosen, ImportPreview, NewGroup, Outcome, Source } from '@/lib/imports';
import { reveal } from '@/lib/reveal';
import type { SharedProps } from '@/lib/types';

interface Props {
    source: Source;
    /** The files it was read from. They're only here, so they go along again. */
    files: File[];
    preview: ImportPreview;
    onDone: (outcome: Outcome) => void;
    onStartOver: () => void;
}

interface NewImport {
    space_id: number;
    from: Source;
    files: File[];
    chosen: string;
    read: string;
    seen: string;
    key: string;
}

/** Everything that was found, to pick from. */
export default function ImportReview({ source, files, preview, onDone, onStartOver }: Props) {
    const { space, spaces } = usePage<SharedProps>().props;
    const { bots, groups, skipped, already, seen, key } = preview;
    // Someone may open another space elsewhere in the meantime...
    const [into] = useState(space);
    const [chosen, setChosen] = useState<Chosen>(() => chooseAll(preview));
    const [read, setRead] = useState<Chosen>(() => readAlready(preview));
    const [problem, setProblem] = useState<string>();
    const form = useHttp<NewImport, Outcome>({
        space_id: into.id,
        from: source,
        files,
        chosen: '',
        read: '',
        seen,
        key,
    });
    const errors: Partial<Record<string, string>> = form.errors;
    const isHere = new Set(already);
    const ticked = bots.filter(({ id }) => chosen.has(id)).length;

    function make() {
        setProblem(undefined);
        form.transform((data) => ({
            ...data,
            chosen: listChosen(preview, chosen),
            read: [...read].join(','),
        }));
        form.post('/import', { onSuccess: onDone }).catch((error: unknown) =>
            setProblem(explainFailure(error)),
        );
    }

    return (
        <div className="space-y-6">
            <div className="space-y-1">
                <h2 tabIndex={-1} ref={focus} className="text-heading3 font-medium outline-none">
                    {source === 'nanocrew'
                        ? count(bots.length, 'nano', 'nanos')
                        : count(bots.length, 'bot', 'bots')}{' '}
                    found
                </h2>
                <p className="text-body text-muted-foreground">
                    Each one you tick becomes a nano{spaces.length > 1 && ` in ${into.name}`}. Look
                    at what’s in it first, because it will follow its instructions as if you wrote
                    them.
                </p>
                {preview.had_hidden && (
                    <p className="text-body-sm text-warning">
                        There were characters nobody can see. They were taken out.
                    </p>
                )}
                {preview.secrets.length > 0 && (
                    <p className="text-body-sm text-warning">
                        Left out what looked like {preview.secrets.join(', ')}.
                    </p>
                )}
            </div>
            <ul className="divide-y rounded-xl border">
                {bots.map((bot) => (
                    <BotPreview
                        key={bot.id}
                        bot={bot}
                        isHere={isHere.has(bot.id)}
                        isRead={read.has(bot.id)}
                        chosen={chosen}
                        onRead={() => setRead(choose(read, [bot.id], true))}
                        onChange={setChosen}
                    />
                ))}
            </ul>
            {groups.length > 0 && <Groups preview={preview} chosen={chosen} onChange={setChosen} />}
            <LeftOut files={skipped.map(({ name, reason }) => ({ path: name, reason }))} />
            <p className="text-body-sm text-muted-foreground">
                Memory, skills and routines stay marked as not checked until you’ve said they look
                right. Keys are found by how they look, so make sure none is left.
            </p>
            <Problem text={problem ?? Object.values(errors)[0]} />
            <div className="flex flex-wrap gap-2">
                <Button size="lg" disabled={form.processing || ticked === 0} onClick={make}>
                    {form.processing ? 'Importing' : `Import ${count(ticked, 'nano', 'nanos')}`}
                </Button>
                <Button size="lg" variant="ghost" disabled={form.processing} onClick={onStartOver}>
                    Start over
                </Button>
            </div>
        </div>
    );
}

/** What was there before is gone, so this is what gets read out next. */
function focus(heading: HTMLHeadingElement | null) {
    heading?.focus();
}

interface GroupsProps {
    preview: ImportPreview;
    chosen: Chosen;
    onChange: (chosen: Chosen) => void;
}

function Groups({ preview: { bots, groups }, chosen, onChange }: GroupsProps) {
    const byId = new Map(bots.map(({ id, name }) => [id, reveal(name)]));
    const names = ({ members }: NewGroup) => members.map((id) => byId.get(id));

    return (
        <section aria-labelledby="groups" className="space-y-2">
            <h3 id="groups" className="text-body-lg font-medium">
                Groups
            </h3>
            <ul className="divide-y rounded-xl border">
                {groups.map((group) => {
                    const problem = whyNoGroup(group, chosen);

                    return (
                        <li key={group.id} className="p-4">
                            <Tick
                                checked={!problem && chosen.has(group.id)}
                                disabled={problem !== undefined}
                                onChange={(on) => onChange(choose(chosen, [group.id], on))}
                            >
                                <span className="block font-medium">{reveal(group.name)}</span>
                                <span className="block text-body-sm text-muted-foreground">
                                    {names(group).join(', ')}
                                    {group.missing > 0 &&
                                        `, without ${count(group.missing, 'member', 'members')} who ${group.missing === 1 ? 'isn’t' : 'aren’t'} in this import`}
                                    {problem && `. ${problem}`}
                                </span>
                            </Tick>
                        </li>
                    );
                })}
            </ul>
        </section>
    );
}
