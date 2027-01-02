import { useEffect, useEffectEvent, useRef } from 'react';
import type { ReactNode } from 'react';

import CommentSelected from '@/components/artifacts/CommentSelected';
import type { Commenting, Spot } from '@/lib/comments';
import { rangeOf, selectedIn, textIn } from '@/lib/marked-text';
import { useSelected } from '@/lib/selection';

/** What `data-selectable` says round an artifact. */
const NAME = 'artifact';

/** What `::highlight` calls them in the styles. */
const ALL = 'commented';
const ACTIVE = 'commented-active';

interface Props {
    /** Without it, nobody can say anything here. */
    commenting?: Commenting;
    children: ReactNode;
}

/** Text that people can comment on. What they select gets a button, and what has a comment is marked. */
export default function CommentedText({ commenting, children }: Props) {
    return commenting ? <Marked commenting={commenting}>{children}</Marked> : children;
}

function Marked({ commenting, children }: Required<Props>) {
    const { marks, active, asked, onPick, onOpen } = commenting;
    const home = useRef<HTMLDivElement>(null);
    const ranges = useRef(new Map<number, Range>());
    const selected = useSelected(NAME);

    const mark = useEffectEvent(() => {
        const text = home.current && textIn(home.current);

        // Older browsers only show the list...
        if (!text || !('highlights' in CSS)) {
            return;
        }

        const found = marks.flatMap(({ id, spot }): [number, Range][] => {
            const range = rangeOf(text, spot);

            return range ? [[id, range]] : [];
        });
        const shown = active && rangeOf(text, active);

        ranges.current = new Map(found);
        CSS.highlights.set(ALL, new Highlight(...ranges.current.values()));
        CSS.highlights.set(ACTIVE, new Highlight(...(shown ? [shown] : [])));
    });

    // What's in it can come in parts, such as the colours of code...
    useEffect(() => {
        const element = home.current;

        if (!element) {
            return undefined;
        }

        let frame = 0;
        const observer = new MutationObserver(() => {
            cancelAnimationFrame(frame);
            frame = requestAnimationFrame(mark);
        });
        observer.observe(element, { childList: true, characterData: true, subtree: true });

        return () => {
            observer.disconnect();
            cancelAnimationFrame(frame);

            if ('highlights' in CSS) {
                CSS.highlights.delete(ALL);
                CSS.highlights.delete(ACTIVE);
            }
        };
    }, []);

    useEffect(() => mark(), [marks, active]);

    const goThere = useEffectEvent(() => {
        const text = home.current && textIn(home.current);
        const range = text && active && rangeOf(text, active);

        range?.startContainer.parentElement?.scrollIntoView({
            block: 'center',
            behavior: 'smooth',
        });
    });

    useEffect(() => {
        if (asked > 0) {
            goThere();
        }
    }, [asked]);

    // The list has the same for the keyboard, so this is only for what a mouse or a finger finds there...
    const openAt = useEffectEvent((event: MouseEvent) => {
        const isOther = event.target instanceof Element && event.target.closest('a, button, input');

        if (isOther || !(getSelection()?.isCollapsed ?? true)) {
            return;
        }

        const { clientX: x, clientY: y } = event;
        const hit = [...ranges.current].find(([, range]) =>
            [...range.getClientRects()].some(
                ({ left, right, top, bottom }) =>
                    x >= left && x <= right && y >= top && y <= bottom,
            ),
        );

        if (hit) {
            onOpen(hit[0]);
        }
    });

    useEffect(() => {
        const element = home.current;
        element?.addEventListener('click', openAt);

        return () => element?.removeEventListener('click', openAt);
    }, []);

    /** What's selected, before the press can end that. */
    const picked = useRef<Spot>(undefined);

    function remember() {
        picked.current = home.current ? selectedIn(home.current) : undefined;
    }

    function pick() {
        const spot = picked.current ?? (home.current ? selectedIn(home.current) : undefined);
        picked.current = undefined;

        if (spot && onPick) {
            getSelection()?.removeAllRanges();
            onPick(spot);
        }
    }

    return (
        <div className="relative">
            <div ref={home} data-selectable={NAME}>
                {children}
            </div>
            {selected && onPick && (
                <CommentSelected place={selected.place} onDown={remember} onPick={pick} />
            )}
        </div>
    );
}
