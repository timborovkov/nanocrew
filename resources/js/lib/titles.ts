import { isForOutsiders } from '@/lib/outsiders';

const APP = 'Nanocrew';

/** What the browser's tab says: the page first, because a narrow tab only shows the beginning. */
export function tabTitle(title: string, url: string): string {
    // A page someone shared is theirs, and its title is also the name of the PDF...
    if (isForOutsiders(url)) {
        return title;
    }

    return title ? `${title} · ${APP}` : APP;
}
