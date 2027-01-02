import { router } from '@inertiajs/react';

import type { ListedPage, OwnPage } from '@/lib/pages';
import { inBackground, inTurn, orSay } from '@/lib/saves';
import type { PinnedPage } from '@/lib/types';

/** All that says on some page whether an artifact is pinned. */
interface Props {
    [key: string]: unknown;
    page?: OwnPage;
    artifact?: { page: OwnPage } | null;
    pages?: ListedPage[];
    pinnedPages?: PinnedPage[];
}

/** The same once one is pinned or not, for as long as the server hasn't answered. */
export function withPagePin(props: Props, id: number, pinned: boolean): Props {
    const { page, artifact, pages, pinnedPages } = props;
    const change = <T extends { id: number; pinned: boolean }>(one: T): T =>
        one.id === id ? { ...one, pinned } : one;

    return {
        ...(page && { page: change(page) }),
        ...(artifact && { artifact: { ...artifact, page: change(artifact.page) } }),
        ...(pages && { pages: pages.map(change) }),
        // Its row in the sidebar comes with the answer, because that knows its icon...
        ...(pinnedPages &&
            !pinned && { pinnedPages: pinnedPages.filter((other) => other.id !== id) }),
    };
}

/** Keep an artifact in someone's own sidebar, or take it out. Nobody else sees a change. */
export function togglePagePin(
    page: { id: number; pinned: boolean },
    onProblem: (problem?: string) => void,
): void {
    onProblem(undefined);
    inTurn((done) =>
        router.visit(`/pages/${page.id}/pin`, {
            ...inBackground,
            method: page.pinned ? 'delete' : 'post',
            only: ['page', 'artifact', 'pages', 'pinnedPages'],
            optimistic: (props) => withPagePin(props as Props, page.id, !page.pinned),
            ...orSay(onProblem),
            onFinish: done,
        }),
    );
}
