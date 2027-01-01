import { router, usePage } from '@inertiajs/react';
import { createContext, useEffect, useEffectEvent, useLayoutEffect, useRef, useState } from 'react';
import type { PointerEvent } from 'react';

import { dropEntry, makeEntry } from '@/lib/entries';
import { isStill, usePhone } from '@/lib/media';
import { canBePulled, goesAway, isOverList, openedFromList, tabOf } from '@/lib/screens';
import type { Entry } from '@/lib/screens';
import { followSwipe } from '@/lib/swipe';
import type { SharedProps } from '@/lib/types';
import { entryIndex } from '@/lib/use-stay';
import { opensPage } from '@/lib/visiting';
import type { Visit } from '@/lib/visiting';

/** As long as `--push` in motion.css. */
const PUSH = 380;
/** How far the list below moves along, as in motion.css. */
const ALONG = 28;
/** This close to the edge, the phone has a gesture of its own. */
const EDGE = 24;

/** What a finger moves by itself, so a page shouldn't come along. */
const MOVABLE =
    'input, textarea, select, canvas, video, [contenteditable], .side-panel, .app-cover';

/** Leads back to the list at once on a phone, if that's where a page is. */
export const WayBack = createContext<(() => void) | undefined>(undefined);

/** Which entry in the browser's history was opened from the list, if any that's still there was. */
let fromList: number | undefined;

/**
 * What a phone shows, where chats lie on top of their list. A chat slides in as soon as it's pressed. Going
 * back or a finger pulls it away again, and only then the address changes. A wider screen has room for both,
 * so there nothing of this counts.
 */
export function useStack(here: string, visiting: Visit | undefined) {
    const isPhone = usePhone();
    const { isMoving, move } = useMoving();
    const [left, setLeft] = useLeft(here, visiting !== undefined, move);
    const goesIn = isPhone && isOnList(here, left) && !!visiting && isOverList(visiting.path);
    const [wentIn, setWentIn] = useState(goesIn);
    const path = visiting && (goesIn || visiting.slow) ? visiting.path : here;
    const shown = shownAt(path, left);
    const canLeave = isPhone && shown === 'top' && isOverList(path);

    if (wentIn !== goesIn) {
        setWentIn(goesIn);

        if (goesIn) {
            move();
        }
    }

    // Before the browser draws the first step of it...
    useLayoutEffect(() => {
        if (!goesIn) {
            return undefined;
        }

        makeEntry();

        return dropEntry;
    }, [goesIn]);

    useEffect(watchEntries, []);
    useKnownList();

    function leave() {
        if (visiting) {
            router.cancelAll({ async: false, prefetch: false });
        }

        move();
        setLeft(here === '/' ? undefined : here);
    }

    const { stage, isHeld, pull } = usePull(path, leave, move);

    return {
        goesIn,
        leave: canLeave ? leave : undefined,
        pull: canLeave ? pull : undefined,
        stage: {
            ref: stage,
            'data-shown': shown,
            'data-moves': isMoving || undefined,
            'data-held': isHeld || undefined,
        },
    };
}

function isOnList(path: string, left: string | undefined): boolean {
    return path === '/' || path === left;
}

function shownAt(path: string, left: string | undefined): 'list' | 'tab' | 'top' {
    if (isOnList(path, left)) {
        return 'list';
    }

    return tabOf(path) ? 'tab' : 'top';
}

/** Whether the screens are changing places. */
function useMoving(): { isMoving: boolean; move: () => void } {
    /** Counts, so that one that begins during another gets all of its time. */
    const [moves, setMoves] = useState(0);

    useEffect(() => {
        // Setting it to what it already is, React may do that only after the next move has begun...
        if (moves === 0) {
            return undefined;
        }

        const timer = setTimeout(() => setMoves(0), PUSH);

        return () => clearTimeout(timer);
    }, [moves]);

    // Without motion, one takes the other's place at once...
    return { isMoving: moves > 0, move: () => isStill() || setMoves((before) => before + 1) };
}

/** The chat that was put away, until the page follows. */
function useLeft(here: string, isGoing: boolean, onReturn: () => void) {
    const [left, setLeft] = useState<string>();
    const follow = useEffectEvent(() => goToList(() => setLeft(undefined)));

    // Once another page is there, whoever comes back to that chat wants to see it...
    if (left !== undefined && left !== here) {
        setLeft(undefined);
    }

    const reopen = useEffectEvent(() => {
        setLeft(undefined);
        onReturn();
    });

    // Someone who presses that same chat again wants it back. To the browser, they never left it...
    useEffect(() => {
        if (left === undefined) {
            return undefined;
        }

        const stop = router.on('start', ({ detail: { visit } }) => {
            if (opensPage(visit) && visit.url.pathname === left) {
                reopen();
            }
        });

        return () => stop();
    }, [left]);

    // Someone who already presses another chat goes there instead...
    useEffect(() => {
        if (left === undefined || isGoing) {
            return undefined;
        }

        const timer = setTimeout(() => follow(), isStill() ? 0 : PUSH);

        return () => clearTimeout(timer);
    }, [left, isGoing]);

    return [left, setLeft] as const;
}

/** Lets a finger pull the page away. */
function usePull(path: string, leave: () => void, move: () => void) {
    const stage = useRef<HTMLDivElement>(null);
    const [isHeld, setHeld] = useState(false);

    // With the styles that move it already there, it goes on from where the finger let go...
    useLayoutEffect(() => {
        if (!isHeld) {
            place(stage.current);
        }
    }, [isHeld]);

    function pull(event: PointerEvent<HTMLElement>) {
        if (!canBePulled(path) || !isForPage(event)) {
            return;
        }

        const width = window.innerWidth;
        const letGo = () => {
            setHeld(false);
            move();
        };

        followSwipe(
            event.nativeEvent,
            { toward: 'right' },
            {
                onStart: () => setHeld(true),
                onMove: (pulled) => place(stage.current, Math.min(1, pulled / width)),
                onEnd: (pulled, speed) => {
                    letGo();

                    if (goesAway(pulled, width, speed)) {
                        leave();
                    }
                },
                onCancel: letGo,
            },
        );
    }

    return { stage, isHeld, pull };
}

function isForPage(event: PointerEvent<HTMLElement>): boolean {
    const target = event.target as Element;

    return (
        event.pointerType === 'touch' &&
        event.isPrimary &&
        event.clientX >= EDGE &&
        // Not in a dialog, whose events come here too...
        event.currentTarget.contains(target) &&
        target.closest(MOVABLE) === null &&
        !isInWide(target) &&
        getSelection()?.isCollapsed !== false
    );
}

/** Whether a finger moves something sideways there, like a wide table. */
function isInWide(target: Element): boolean {
    for (
        let element: Element | null = target;
        element && !element.matches('.app-page, [data-scroller]');
        element = element.parentElement
    ) {
        if (
            element.scrollWidth > element.clientWidth &&
            /auto|scroll/.test(getComputedStyle(element).overflowX)
        ) {
            return true;
        }
    }

    return false;
}

/** Put the page and the list below where a finger has them, or back into the hands of the styles. */
function place(stage: HTMLElement | null, part?: number): void {
    const move = (selector: string, to: number) =>
        stage?.querySelectorAll<HTMLElement>(`:scope > ${selector}`).forEach((element) => {
            element.style.translate = part === undefined ? '' : `${to}% 0`;
        });

    move('.app-page', (part ?? 0) * 100);
    move('.app-under', ((part ?? 0) - 1) * ALONG);
}

/** What the browser kept of the list is as old as when someone left it, so it gets what's known now. */
function useKnownList(): void {
    const { props } = usePage<SharedProps>();
    const update = useEffectEvent(() => {
        const { crew, groups, archived, toApprove } = props;
        const stop = router.on('navigate', () => {
            stop();

            if (location.pathname === '/') {
                router.replace({
                    preserveScroll: true,
                    preserveState: true,
                    props: (old) => ({ ...old, crew, groups, archived, toApprove }),
                });
            }
        });
    });

    useEffect(() => {
        // The page someone leaves is still there then...
        const onPopState = () => {
            if (location.pathname === '/') {
                update();
            }
        };

        window.addEventListener('popstate', onPopState);

        return () => window.removeEventListener('popstate', onPopState);
    }, []);
}

/** Back in the browser's history if the list was there right before, so it doesn't fill up with it. */
function goToList(onDone: () => void): void {
    if (fromList === undefined || fromList !== entryIndex()) {
        router.visit('/', {
            showProgress: false,
            // Someone who presses another chat meanwhile still sees the list, until that's there...
            onFinish: ({ interrupted }) => interrupted || onDone(),
        });

        return;
    }

    window.history.back();
}

function watchEntries(): () => void {
    let before: Entry = { path: location.pathname, index: entryIndex() };

    return router.on('navigate', () => {
        const now = { path: location.pathname, index: entryIndex() };

        fromList = openedFromList(fromList, before, now);
        before = now;
    });
}
