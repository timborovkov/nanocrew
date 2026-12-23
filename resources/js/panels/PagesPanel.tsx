import { Link, usePage } from '@inertiajs/react';
import { FileChartColumnIcon, GlobeIcon, ListIcon } from 'lucide-react';
import { useState } from 'react';

import PageMenu from '@/components/pages/PageMenu';
import Problem from '@/components/Problem';
import { Input } from '@/components/ui/input';
import { searchPages } from '@/lib/pages';
import type { ListedList, ListedPage } from '@/lib/pages';
import { reveal } from '@/lib/reveal';
import { shortTime } from '@/lib/time';
import type { Nano } from '@/lib/types';

/** Fewer than this fit on the screen, so there's nothing to search. */
const SEARCH_FROM = 8;

export default function PagesPanel({ nano }: { nano: Nano }) {
    const { pages, lists } = usePage<{ pages: ListedPage[]; lists: ListedList[] }>().props;
    const [search, setSearch] = useState('');
    const [error, setError] = useState<string>();
    const found = searchPages(pages, search);
    const pinned = found.filter((page) => page.pinned);
    const others = found.filter((page) => !page.pinned);

    return (
        <div className="space-y-4 p-4">
            <p className="text-body-sm text-muted-foreground">
                Reports, dashboards, trackers and other pages {nano.name} makes. Ask for one in the
                chat.
            </p>
            {pages.length >= SEARCH_FROM && (
                <Input
                    type="search"
                    aria-label="Search pages"
                    placeholder="Search"
                    value={search}
                    onChange={(event) => setSearch(event.target.value)}
                />
            )}
            <Problem text={error} />
            {found.length === 0 && (
                <p className="py-6 text-center text-body text-muted-foreground">
                    {pages.length === 0 ? 'No pages yet.' : 'No pages match.'}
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
    // Whoever may delete a nano may manage its pages...
    const { mayDelete } = usePage<{ mayDelete: boolean }>().props;

    return (
        <section className="space-y-2">
            {title && <h3 className="text-label text-muted-foreground">{title}</h3>}
            <ul className="space-y-2">
                {pages.map((page) => (
                    <li
                        key={page.id}
                        className="relative flex items-center gap-3 rounded-xl border bg-card p-3 has-[a:focus-visible]:ring-3 has-[a:focus-visible]:ring-ring/50"
                    >
                        <FileChartColumnIcon
                            aria-hidden="true"
                            className="size-5 shrink-0 text-muted-foreground"
                        />
                        <div className="min-w-0 flex-1">
                            <Link
                                href={`/pages/${page.id}`}
                                className="block truncate text-body font-medium outline-none after:absolute after:inset-0"
                            >
                                {reveal(page.title)}
                            </Link>
                            <p className="flex items-center gap-1 text-label text-muted-foreground">
                                {shortTime(page.saved_at)}
                                {page.shared && (
                                    <>
                                        <span aria-hidden="true">·</span>
                                        <GlobeIcon aria-hidden="true" className="size-3" /> Anyone
                                        with the link
                                    </>
                                )}
                            </p>
                        </div>
                        <div className="relative">
                            <PageMenu page={page} mayManage={mayDelete} onError={onError} />
                        </div>
                    </li>
                ))}
            </ul>
        </section>
    );
}
