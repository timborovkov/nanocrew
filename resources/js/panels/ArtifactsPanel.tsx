import { Link, usePage } from '@inertiajs/react';
import { GlobeIcon, ListIcon, ShapesIcon } from 'lucide-react';
import { useState } from 'react';

import ArtifactLink from '@/components/artifacts/ArtifactLink';
import { KIND_ICONS } from '@/components/artifacts/kindIcon';
import Choice from '@/components/Choice';
import PageMenu from '@/components/pages/PageMenu';
import Problem from '@/components/Problem';
import { Input } from '@/components/ui/input';
import { KINDS, kindsIn } from '@/lib/artifacts';
import type { Kind } from '@/lib/artifacts';
import { searchPages } from '@/lib/pages';
import type { ListedList, ListedPage } from '@/lib/pages';
import { reveal } from '@/lib/reveal';
import { shortTime } from '@/lib/time';
import type { Nano } from '@/lib/types';

/** Fewer than this fit on the screen, so there's nothing to search. */
const SEARCH_FROM = 8;

export default function ArtifactsPanel({ nano }: { nano: Nano }) {
    const { pages: all, lists } = usePage<{ pages: ListedPage[]; lists: ListedList[] }>().props;
    const pages = all.filter(({ is_others: isOthers }) => !isOthers);
    const [search, setSearch] = useState('');
    const [chosen, setChosen] = useState<Kind | 'all'>('all');
    const [error, setError] = useState<string>();
    const kinds = kindsIn(pages);
    // The last one of a kind may have been deleted since...
    const kind = kinds.some(({ value }) => value === chosen) ? chosen : 'all';
    const found = searchPages(pages, search).filter((page) => kind === 'all' || page.kind === kind);
    const pinned = found.filter((page) => page.pinned);
    const others = found.filter((page) => !page.pinned);

    return (
        <div className="space-y-4 p-4">
            {pages.length === 0 ? (
                <div className="space-y-1 px-4 py-10 text-center text-muted-foreground">
                    <ShapesIcon aria-hidden="true" className="mx-auto mb-3 size-6" />
                    <p className="text-body font-medium text-foreground">No artifacts yet</p>
                    <p className="text-body-sm">
                        Documents, code, drawings and pages with figures that {nano.name} makes will
                        be here. Ask for one in the chat.
                    </p>
                </div>
            ) : (
                <p className="text-body-sm text-muted-foreground">
                    Documents, code, drawings and pages with figures that {nano.name} makes. Ask for
                    one in the chat.
                </p>
            )}
            {pages.length >= SEARCH_FROM && (
                <div className="flex gap-2">
                    <Input
                        type="search"
                        aria-label="Search artifacts"
                        placeholder="Search"
                        value={search}
                        className="min-w-0 flex-1"
                        onChange={(event) => setSearch(event.target.value)}
                    />
                    {kinds.length > 1 && (
                        <Choice
                            aria-label="Kind"
                            value={kind}
                            options={[{ value: 'all', label: 'All kinds' }, ...kinds]}
                            className="w-32 shrink-0"
                            onChange={setChosen}
                        />
                    )}
                </div>
            )}
            <Problem text={error} />
            {pages.length > 0 && found.length === 0 && (
                <p className="py-6 text-center text-body text-muted-foreground">
                    No artifacts match.
                </p>
            )}
            {pinned.length > 0 && <Group title="Pinned" pages={pinned} onError={setError} />}
            {others.length > 0 && (
                <Group
                    title={pinned.length > 0 ? 'Others' : undefined}
                    pages={others}
                    onError={setError}
                />
            )}
            {lists.length > 0 && <Lists lists={lists} />}
        </div>
    );
}

/** Every list of the space, whichever nano made it. */
function Lists({ lists }: { lists: ListedList[] }) {
    return (
        <section className="space-y-2">
            <h3 className="text-label text-muted-foreground">Lists in this space</h3>
            <ul className="space-y-2">
                {lists.map((list) => (
                    <li key={list.id}>
                        <Link
                            href={`/lists/${list.id}`}
                            className="flex items-center gap-3 rounded-xl border bg-card p-3 text-body outline-none focus-visible:ring-3 focus-visible:ring-ring/50"
                        >
                            <ListIcon
                                aria-hidden="true"
                                className="size-5 shrink-0 text-muted-foreground"
                            />
                            <span className="min-w-0 flex-1 truncate font-medium">
                                {reveal(list.name)}
                            </span>
                            <span className="text-label text-muted-foreground tabular-nums">
                                {list.records}
                                <span className="sr-only"> records</span>
                            </span>
                        </Link>
                    </li>
                ))}
            </ul>
        </section>
    );
}

interface GroupProps {
    title?: string;
    pages: ListedPage[];
    onError: (problem?: string) => void;
}

function Group({ title, pages, onError }: GroupProps) {
    // Whoever may delete a nano may manage its artifacts...
    const { mayDelete } = usePage<{ mayDelete: boolean }>().props;

    return (
        <section className="space-y-2">
            {title && <h3 className="text-label text-muted-foreground">{title}</h3>}
            <ul className="space-y-2">
                {pages.map((page) => (
                    <Row key={page.id} page={page} mayManage={mayDelete} onError={onError} />
                ))}
            </ul>
        </section>
    );
}

interface RowProps {
    page: ListedPage;
    mayManage: boolean;
    onError: (problem?: string) => void;
}

function Row({ page, mayManage, onError }: RowProps) {
    const Icon = KIND_ICONS[page.kind];

    return (
        <li className="relative flex items-center gap-3 rounded-xl border bg-card p-3 has-[a:focus-visible]:ring-3 has-[a:focus-visible]:ring-ring/50">
            <Icon aria-hidden="true" className="size-5 shrink-0 text-muted-foreground" />
            <div className="min-w-0 flex-1">
                <ArtifactLink
                    id={page.id}
                    className="block truncate text-body font-medium outline-none after:absolute after:inset-0"
                >
                    {reveal(page.title)}
                </ArtifactLink>
                <p className="flex items-center gap-1 text-label whitespace-nowrap text-muted-foreground">
                    {KINDS[page.kind]}
                    <span aria-hidden="true">·</span>
                    {shortTime(page.saved_at)}
                    {page.shared && (
                        <>
                            <span aria-hidden="true">·</span>
                            <GlobeIcon aria-hidden="true" className="size-3" /> Public link
                        </>
                    )}
                </p>
            </div>
            <div className="relative">
                <PageMenu page={page} mayManage={mayManage} onError={onError} />
            </div>
        </li>
    );
}
