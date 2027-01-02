import { useState } from 'react';

import { threadsOf } from '@/lib/comments';
import type { ArtifactComments, Commenting, Mark, Place, Spot, Thread } from '@/lib/comments';

/** Everything about the comments on the artifact that's open. */
export interface CommentsState {
    place: Place;
    /** Whether they can only read these. */
    isReader: boolean;
    threads: Thread[];
    /** How many aren't done. */
    open: number;
    isOpen: boolean;
    /** The comment that's being looked at. */
    chosen?: number;
    /** What the one that's being written is about, if that isn't all of it. */
    spot?: Spot;
    /** Counts up each time someone starts one, so the field gets the focus. */
    started: number;
    onOpen: (isOpen: boolean) => void;
    onChoose: (id: number) => void;
    onSpot: (spot?: Spot) => void;
    /** What the artifact itself needs of it. */
    view: Commenting;
}

/** `isReader` is for someone who can't say anything. */
export function useComments(
    place: Place,
    comments: ArtifactComments | null | undefined,
    isReader = false,
): CommentsState {
    const [isOpen, setOpen] = useState(false);
    const [chosen, setChosen] = useState<number>();
    const [spot, setSpot] = useState<Spot>();
    const [started, setStarted] = useState(0);
    const [asked, setAsked] = useState(0);
    const threads = threadsOf(comments?.all ?? []);
    const marks = threads.flatMap(({ comment }): Mark[] =>
        comment.spot && !comment.is_done ? [{ id: comment.id, spot: comment.spot }] : [],
    );
    const about = threads.find(({ comment }) => comment.id === chosen)?.comment.spot;

    return {
        place,
        isReader,
        threads,
        open: threads.filter(({ comment }) => !comment.is_done).length,
        isOpen,
        chosen,
        spot,
        started,
        onOpen: (next) => {
            setOpen(next);
            setChosen(undefined);
            setSpot(undefined);
        },
        onChoose: (id) => {
            setSpot(undefined);
            setChosen(id);
            setAsked(asked + 1);
        },
        onSpot: setSpot,
        view: {
            marks,
            active: isOpen ? (spot ?? about ?? undefined) : undefined,
            asked,
            onPick: isReader
                ? undefined
                : (next) => {
                      setOpen(true);
                      setChosen(undefined);
                      setSpot(next);
                      setStarted(started + 1);
                  },
            onOpen: (id) => {
                setOpen(true);
                setSpot(undefined);
                setChosen(id);
            },
        },
    };
}
