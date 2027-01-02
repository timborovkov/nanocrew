import { Head, Link, router } from '@inertiajs/react';
import { SearchIcon } from 'lucide-react';
import { useEffect, useRef } from 'react';

import Face from '@/components/Face';
import GroupFace from '@/components/groups/GroupFace';
import PageHeader from '@/components/PageHeader';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { reveal } from '@/lib/reveal';
import {
    addressOf,
    countOf,
    placed,
    SEARCH,
    SEARCH_FIELD,
    whenOf,
    writerOf,
} from '@/lib/chat-search';
import type { Found, Place, Results } from '@/lib/chat-search';

interface Props {
    query: string;
    results: Results;
}

/** How long someone has to stop typing before it looks. */
const PAUSE = 250;

/** Finds something that was said, in all chats of all spaces. */
export default function Index({ query, results }: Props) {
    const waiting = useRef<ReturnType<typeof setTimeout>>(undefined);
    const places = new Map(results.chats.map((place) => [place.path, place]));

    useEffect(() => () => clearTimeout(waiting.current), []);

    function look(q: string, limit?: number) {
        clearTimeout(waiting.current);
        router.get(
            SEARCH,
            { ...(q.trim() && { q: q.trim() }), ...(limit && { limit }) },
            {
                only: ['query', 'results'],
                preserveState: true,
                preserveScroll: true,
                // Going back leads to where they came from, not through what they typed...
                replace: true,
            },
        );
    }

    return (
        <div className="flex h-full min-h-0 flex-col">
            <Head title="Search" />
            <PageHeader>
                <h1 className="sr-only">Search all chats</h1>
                <form
                    role="search"
                    className="relative mx-auto w-full max-w-(--chat-column)"
                    onSubmit={(event) => {
                        event.preventDefault();
                        look(asText(new FormData(event.currentTarget).get('q')));
                    }}
                >
                    <SearchIcon
                        aria-hidden="true"
                        className="pointer-events-none absolute top-1/2 left-3 size-4 -translate-y-1/2 text-muted-foreground"
                    />
                    <Input
                        id={SEARCH_FIELD}
                        name="q"
                        type="search"
                        aria-label="Search all chats"
                        placeholder="Search all chats"
                        autoComplete="off"
                        // Whoever opens this wants to type...
                        autoFocus={!query}
                        enterKeyHint="search"
                        maxLength={200}
                        className="pl-9"
                        defaultValue={query}
                        onChange={({ target, nativeEvent }) => {
                            clearTimeout(waiting.current);

                            // Half a word in Japanese or Chinese finds nothing...
                            if (!(nativeEvent instanceof InputEvent && nativeEvent.isComposing)) {
                                waiting.current = setTimeout(() => look(target.value), PAUSE);
                            }
                        }}
                        onCompositionEnd={({ currentTarget }) => look(currentTarget.value)}
                    />
                </form>
            </PageHeader>
            <div data-scroller scroll-region="" className="min-h-0 flex-1 overflow-y-auto">
                <div className="chat-column pt-3 pb-[calc(3rem+var(--safe-bottom))]">
                    <p role="status" className="px-3 py-2 text-body-sm text-muted-foreground">
                        {query.trim()
                            ? countOf(results)
                            : 'Finds what you, others and nanos wrote, in every chat you can open.'}
                    </p>
                    <ul className="space-y-0.5">
                        {results.found.map((found) => {
                            const place = places.get(found.chat);

                            return (
                                place && (
                                    <li key={`${found.chat} ${found.key}`}>
                                        <Result found={found} place={place} />
                                    </li>
                                )
                            );
                        })}
                    </ul>
                    {results.more && (
                        <Button
                            variant="outline"
                            className="mt-4 ml-3"
                            onClick={() => look(query, results.more ?? undefined)}
                        >
                            Show more
                        </Button>
                    )}
                </div>
            </div>
        </div>
    );
}

function asText(value: FormDataEntryValue | null): string {
    return typeof value === 'string' ? value : '';
}

function Result({ found, place }: { found: Found; place: Place }) {
    const writer = writerOf(found, place);
    const about = [place.with && `with ${place.with}`, place.space, place.archived && 'Archived']
        .filter(Boolean)
        .join(', ');

    return (
        <Link
            href={addressOf(found)}
            className="flex gap-3 rounded-xl px-3 py-2.5 outline-none hover:bg-muted focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset"
        >
            {place.is_group ? (
                <GroupFace members={place.faces} className="size-10" />
            ) : (
                place.faces.map((nano) => <Face key={nano.id} nano={nano} className="size-10" />)
            )}
            <span className="min-w-0 flex-1">
                <span className="flex items-baseline gap-2">
                    <span className="truncate text-body font-medium">{place.name}</span>
                    {about && (
                        <span className="min-w-0 truncate text-body-sm text-muted-foreground">
                            {about}
                        </span>
                    )}
                    <time
                        dateTime={found.at}
                        className="ml-auto shrink-0 text-label text-muted-foreground"
                    >
                        {whenOf(found)}
                    </time>
                </span>
                <span className="mt-0.5 line-clamp-3 text-body-sm wrap-anywhere text-muted-foreground">
                    {writer && <span className="text-foreground">{writer}: </span>}
                    <bdi>
                        {placed(found).map(({ text, hit, start }) =>
                            hit ? (
                                <mark
                                    key={start}
                                    className="bg-transparent font-semibold text-foreground"
                                >
                                    {reveal(text)}
                                </mark>
                            ) : (
                                reveal(text)
                            ),
                        )}
                    </bdi>
                </span>
            </span>
        </Link>
    );
}
