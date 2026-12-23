import type { Place, PlaceCard } from '@/lib/types';

interface Details {
    /** What it's for, in one line. */
    about: string;
    keyLabel: string;
    keyHelp: string;
}

export const PLACES: Record<Place, Details> = {
    local: {
        about: 'Docker containers on the machine Nanocrew runs on. Costs nothing extra.',
        keyLabel: '',
        keyHelp: '',
    },
    railway: {
        about: 'A virtual machine for each nano, also when this server can’t run Docker. Railway charges for them while they’re awake.',
        keyLabel: 'Project token',
        keyHelp:
            'Make a project token in the project’s settings on Railway, under Tokens. It can change everything in its environment, so use a project just for this.',
    },
};

export function hasKey({ needs_key, key }: PlaceCard): boolean {
    return !needs_key || key.from !== 'none';
}

export function keyText({ name, needs_key, key }: PlaceCard): string {
    if (!needs_key) {
        return '';
    }

    if (key.from === 'settings') {
        return key.hint ? `Key ending in ${key.hint}` : 'Key saved';
    }

    return key.from === 'server'
        ? 'Uses the key in the server’s configuration'
        : `Connect ${name} to use it`;
}

/** "1 computer" or "3 computers". */
export function countComputers(count: number): string {
    return count === 1 ? '1 computer' : `${count} computers`;
}

/** Says so when some of the computers aren't the owner's own. */
export function whose({ computers, others }: PlaceCard): string {
    if (others === 0) {
        return '';
    }

    if (computers === 1) {
        return ' It belongs to someone else’s nano.';
    }

    return others === 1
        ? ' 1 of them belongs to someone else’s nano.'
        : ` ${others} of them belong to other people’s nanos.`;
}

function where({ place, name }: PlaceCard): string {
    return place === 'local' ? 'on this machine' : `at ${name}`;
}

/** What to know before nanos get their computers somewhere else. */
export function switchWarning(from: PlaceCard, to: PlaceCard): string {
    const start =
        to.computers > 0
            ? `Nanos go back to the computers they had ${where(to)}. One that had none gets an empty one.`
            : 'Every nano starts with an empty computer.';

    return from.computers > 0
        ? `${start} Files aren’t copied. The computers ${where(from)} are stopped and kept with what’s on them, and you can switch back until you remove them.${whose(from)}`
        : start;
}
