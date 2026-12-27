import { Combobox } from '@base-ui/react/combobox';
import { Link, router, usePage } from '@inertiajs/react';
import { CheckIcon, ChevronDownIcon, LockIcon } from 'lucide-react';
import { useState } from 'react';

import Field from '@/components/Field';
import { Spinner } from '@/components/ui/spinner';
import { repositoryHint, repositoryOptions } from '@/lib/repositories';
import type { Repositories, RepositoryOption } from '@/lib/repositories';
import { cn } from '@/lib/utils';

interface Props {
    /** Such as `mara/shop`. Empty until one is picked. */
    value: string;
    error?: string;
    onChange: (repository: string) => void;
}

/** Picks one of someone's own repositories on GitHub, or any other they type. */
export default function RepositoryPicker({ value, error, onChange }: Props) {
    const { repositories: from } = usePage<{ repositories?: Repositories }>().props;
    const [query, setQuery] = useState('');
    const known = from?.state === 'found' ? from.repositories : [];
    const { options, more } = repositoryOptions(known, query);

    function openChange(open: boolean) {
        if (!open) {
            setQuery('');
        } else if (from?.state !== 'found') {
            router.reload({ only: ['repositories'] });
        }
    }

    return (
        <Field label="Repository on GitHub" hint={repositoryHint(value, from)} error={error}>
            {(control) => (
                <Combobox.Root
                    items={options}
                    filter={null}
                    value={options.find(({ name }) => name === value) ?? null}
                    itemToStringLabel={({ name }: RepositoryOption) => name}
                    inputValue={query}
                    onInputValueChange={(next, { reason }) => {
                        // Picking one would otherwise search for it...
                        if (reason !== 'item-press') {
                            setQuery(next);
                        }
                    }}
                    onValueChange={(option) => option && onChange(option.name)}
                    onOpenChange={openChange}
                    autoHighlight
                >
                    <Combobox.Trigger
                        {...control}
                        className="flex h-8 w-full items-center gap-2 rounded-lg border border-input px-3 text-left text-body outline-none hover:bg-accent focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 aria-invalid:border-destructive pointer-coarse:min-h-10 dark:bg-input/30"
                    >
                        <span
                            className={cn(
                                'min-w-0 flex-1 truncate',
                                !value && 'text-muted-foreground',
                            )}
                        >
                            {value || 'Pick a repository'}
                        </span>
                        <ChevronDownIcon className="size-4 shrink-0 text-muted-foreground" />
                    </Combobox.Trigger>
                    <Combobox.Portal>
                        <Combobox.Positioner sideOffset={4} align="start" className="isolate z-50">
                            <Combobox.Popup
                                aria-label="Repository on GitHub"
                                className="flex max-h-[min(24rem,var(--available-height))] w-(--anchor-width) min-w-64 flex-col rounded-lg bg-popover text-popover-foreground shadow-md ring-1 ring-foreground/10 outline-none"
                            >
                                <Combobox.Input
                                    placeholder="Search, or type any owner/name"
                                    aria-label="Search repositories"
                                    autoCapitalize="none"
                                    spellCheck={false}
                                    maxLength={300}
                                    className="w-full border-b bg-transparent px-3 py-2 text-body outline-none placeholder:text-muted-foreground"
                                />
                                <Combobox.List className="min-h-0 overflow-y-auto overscroll-contain p-1 empty:p-0">
                                    {(option: RepositoryOption) => (
                                        <RepositoryItem key={option.name} option={option} />
                                    )}
                                </Combobox.List>
                                {more > 0 && (
                                    <p className="px-3 py-2 text-label text-muted-foreground">
                                        {more} more. Search to find them.
                                    </p>
                                )}
                                {options.length === 0 && <Nothing from={from} query={query} />}
                            </Combobox.Popup>
                        </Combobox.Positioner>
                    </Combobox.Portal>
                </Combobox.Root>
            )}
        </Field>
    );
}

function RepositoryItem({ option }: { option: RepositoryOption }) {
    return (
        <Combobox.Item
            value={option}
            className="flex cursor-default items-center gap-2 rounded-md px-2 py-1.5 text-body outline-none select-none data-highlighted:bg-accent pointer-coarse:min-h-10"
        >
            <span className="min-w-0 flex-1">
                <span className="block truncate">{option.name}</span>
                {option.other && (
                    <span className="block text-label text-muted-foreground">
                        Any repository on GitHub works
                    </span>
                )}
            </span>
            {option.private && (
                <LockIcon
                    role="img"
                    aria-label="Private"
                    className="size-3.5 shrink-0 text-muted-foreground"
                />
            )}
            <Combobox.ItemIndicator>
                <CheckIcon className="size-4" />
            </Combobox.ItemIndicator>
        </Combobox.Item>
    );
}

/** Why there's nothing to pick, and what to do. */
function Nothing({ from, query }: { from: Repositories | undefined; query: string }) {
    if (!from) {
        return (
            <p className="flex items-center gap-2 p-3 text-body-sm text-muted-foreground">
                <Spinner /> Loading your repositories
            </p>
        );
    }

    return (
        <p role="status" className="p-3 text-body-sm text-muted-foreground">
            {from.state === 'not_connected' && (
                <>
                    <Link
                        href="/settings/connections?add=github"
                        className="text-link hover:underline"
                    >
                        Connect GitHub
                    </Link>{' '}
                    with a token to see your repositories here.{' '}
                </>
            )}
            {from.state === 'trouble' && `${from.problem} `}
            {from.state === 'found' && query && 'None of yours match. '}
            {from.state === 'found' && !query && 'Your token can’t see any repository. '}
            For any other, type its full name, such as mara/shop.
        </p>
    );
}
