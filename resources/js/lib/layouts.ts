import type { Card, Chart } from '@/lib/pages';

/** One thing in an answer that a nano laid out. `Component` in `src/models/layout.rs` is the same. */
export type Part =
    | { component: 'Row'; children: Part[] }
    | { component: 'Column' | 'List'; children: Part[] }
    | { component: 'Card'; child: Part }
    | { component: 'Tabs'; tabs: Tab[] }
    | { component: 'Text'; text: string; variant: 'heading' | 'body' | 'caption' | null }
    // Without a number, the picture couldn't be had...
    | { component: 'Image'; path: string; description: string; picture: number | null }
    | { component: 'Icon'; name: IconName }
    | { component: 'Badge'; text: string; tone: Card['tone'] }
    | { component: 'Link'; text: string; url: string }
    | { component: 'Table'; title: string | null; columns: string[]; rows: string[][] }
    | (Omit<Chart, 'kind'> & { component: 'Chart' })
    | { component: 'Figures'; title: string | null; figures: Card[] };

export type PartOf<Name extends Part['component']> = Extract<Part, { component: Name }>;

export interface Tab {
    title: string;
    child: Part;
}

export type IconName =
    | 'calendar'
    | 'check'
    | 'clock'
    | 'info'
    | 'location'
    | 'mail'
    | 'money'
    | 'phone'
    | 'star'
    | 'warning';

export interface Layout {
    id: number;
    root: Part;
}

/** Whether something already has an edge of its own. A card around that would be a box in a box. */
export function hasEdge(part: Part): boolean {
    switch (part.component) {
        case 'Card':
        case 'Table':
        case 'Chart':
        case 'Figures':
            return true;
        case 'Row':
        case 'Column':
        case 'List':
            return part.children.some(hasEdge);
        case 'Tabs':
            return part.tabs.some(({ child }) => hasEdge(child));
        default:
            return false;
    }
}

/** Cards that follow each other belong side by side, even when a nano put them below each other. */
export function inGrids(parts: Part[]): Part[] {
    const groups: Part[][] = [];

    for (const part of parts) {
        const last = groups.at(-1);

        if (part.component === 'Card' && last?.[0]?.component === 'Card') {
            last.push(part);
        } else {
            groups.push([part]);
        }
    }

    return groups.flatMap((group) =>
        group.length > 1 ? [{ component: 'Row' as const, children: group }] : group,
    );
}

/** What tells one from those beside it. */
export function nameOf(part: Part): string {
    const { component } = part;

    if ('text' in part) {
        return `${component} ${part.text}`;
    }

    return 'title' in part && part.title ? `${component} ${part.title}` : component;
}
