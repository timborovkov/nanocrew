import { router } from '@inertiajs/react';
import { useRef, useState } from 'react';

import ConfirmButton from '@/components/ConfirmButton';
import Problem from '@/components/Problem';
import Setting from '@/components/settings/Setting';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Progress } from '@/components/ui/progress';
import { languagesToAdd, named, withAdded, withoutRemoved } from '@/lib/languages';
import { inBackground, orSay } from '@/lib/saves';
import type { LanguagePack, SpokenLanguages } from '@/lib/types';

const URL = '/settings/voice/languages';

/** What this server can write down itself, and for whoever runs it, what else it could. */
export default function Languages({ languages }: { languages: SpokenLanguages }) {
    const { packs, manages } = languages;
    const [problem, setProblem] = useState<string>();
    const heading = useRef<HTMLHeadingElement>(null);

    function add(name: string) {
        setProblem(undefined);
        router.post(
            URL,
            { pack: name },
            {
                ...inBackground,
                ...orSay(setProblem),
                optimistic: () => ({ languages: { manages, packs: withAdded(packs, name) } }),
            },
        );
        // Its row moves away from under the focus...
        heading.current?.focus();
    }

    function remove(name: string) {
        setProblem(undefined);
        router.delete(`${URL}/${name}`, {
            ...inBackground,
            ...orSay(setProblem),
            optimistic: () => ({ languages: { manages, packs: withoutRemoved(packs, name) } }),
        });
        heading.current?.focus();
    }

    return (
        <Setting
            id="languages"
            titleRef={heading}
            title="Languages on this server"
            about={
                <p>
                    What Nanocrew can write down by itself, with TinyASR. It hears which of these
                    someone speaks.
                    {!manages && ' Whoever runs this server can add more.'}
                </p>
            }
            className="space-y-4"
        >
            <ul className="divide-y rounded-xl border">
                {packs
                    .filter(({ is_added }) => is_added)
                    .map((pack) => (
                        <Added
                            key={pack.name}
                            pack={pack}
                            manages={manages}
                            onRetry={() => add(pack.name)}
                            onRemove={() => remove(pack.name)}
                        />
                    ))}
            </ul>
            <Problem text={problem} />
            {manages && <ToAdd packs={packs} onAdd={add} />}
        </Setting>
    );
}

interface AddedProps {
    pack: LanguagePack;
    manages: boolean;
    onRetry: () => void;
    onRemove: () => void;
}

function Added({ pack, manages, onRetry, onRemove }: AddedProps) {
    const { languages, is_built_in } = pack;
    const names = named(languages);

    return (
        <li className="flex items-center gap-3 p-3">
            <div className="min-w-0 flex-1">
                <p className="text-body wrap-anywhere">{names}</p>
                <State pack={pack} names={names} />
            </div>
            {manages && !is_built_in && <Actions {...{ pack, names, onRetry, onRemove }} />}
        </li>
    );
}

/** Whether it's ready, and how far it is if not. */
function State({ pack, names }: { pack: LanguagePack; names: string }) {
    const { progress, megabytes, is_built_in } = pack;

    if (progress?.state === 'failed') {
        return (
            <p role="alert" className="text-body-sm text-destructive">
                {progress.why}
            </p>
        );
    }

    if (progress) {
        return (
            <div className="mt-1 space-y-1.5">
                <p className="text-body-sm text-muted-foreground tabular-nums">
                    {progress.percent}% of {megabytes} MB
                </p>
                <Progress aria-label={`Downloading ${names}`} value={progress.percent} />
            </div>
        );
    }

    return (
        <p className="text-body-sm text-muted-foreground">
            {is_built_in ? 'Comes with Nanocrew' : `${megabytes} MB`}
        </p>
    );
}

interface ActionsProps {
    pack: LanguagePack;
    names: string;
    onRetry: () => void;
    onRemove: () => void;
}

function Actions({ pack: { languages, progress }, names, onRetry, onRemove }: ActionsProps) {
    const them = languages.length > 1 ? 'them' : 'it';

    if (!progress) {
        return (
            <ConfirmButton
                label="Remove"
                title={`Remove ${names}?`}
                action="Remove"
                variant="outline"
                size="sm"
                onConfirm={onRemove}
            >
                {languages.length > 1 && 'They share one file, so they go together. '}
                This server can’t write {them} down then, for anyone here. You can add {them} again
                later.
            </ConfirmButton>
        );
    }

    return (
        <div className="flex shrink-0 gap-2">
            {progress.state === 'failed' && (
                <Button variant="secondary" size="sm" onClick={onRetry}>
                    Try again
                </Button>
            )}
            <Button variant="outline" size="sm" onClick={onRemove}>
                {progress.state === 'failed' ? 'Remove' : 'Cancel'}
            </Button>
        </div>
    );
}

function ToAdd({ packs, onAdd }: { packs: LanguagePack[]; onAdd: (name: string) => void }) {
    const [search, setSearch] = useState('');
    const offers = languagesToAdd(packs, search);

    return (
        <div className="space-y-2">
            <Input
                type="search"
                aria-label="Search languages to add"
                placeholder="Search languages to add"
                value={search}
                onChange={(event) => setSearch(event.target.value)}
            />
            <p role="status" className="text-body-sm text-muted-foreground">
                {offers.length === 0 && 'No other language goes by that.'}
            </p>
            {offers.length > 0 && (
                <ul
                    data-scroller
                    aria-label="Languages to add"
                    className="max-h-80 divide-y overflow-y-auto rounded-xl border"
                >
                    {offers.map(({ name, pack, others }) => (
                        <li key={name} className="flex items-center gap-3 p-3">
                            <div className="min-w-0 flex-1">
                                <p className="text-body wrap-anywhere">{name}</p>
                                <p className="text-body-sm wrap-anywhere text-muted-foreground">
                                    {pack.megabytes} MB
                                    {others.length > 0 && `, with ${named(others)}`}
                                </p>
                            </div>
                            <Button
                                variant="secondary"
                                size="sm"
                                aria-label={`Add ${name}`}
                                onClick={() => onAdd(pack.name)}
                            >
                                Add
                            </Button>
                        </li>
                    ))}
                </ul>
            )}
        </div>
    );
}
