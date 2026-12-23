import type { FilesBefore, OldComputer, Place, PlaceCard } from '@/lib/types';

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
    e2b: {
        about: 'A virtual machine for each nano, also when this server can’t run Docker. E2B charges for them while they’re awake.',
        keyLabel: 'API key',
        keyHelp:
            'Copy an API key from E2B’s dashboard. Connecting makes a template called nanocrew-docker-1 in your account, which nanos’ computers start from. It costs nothing by itself, and it stays there when you disconnect.',
    },
    daytona: {
        about: 'A virtual machine for each nano, also when this server can’t run Docker. Daytona charges for them while they’re awake, and for their disks while they sleep.',
        keyLabel: 'API key',
        keyHelp:
            'Make an API key in Daytona’s dashboard that may write and delete sandboxes and snapshots. Connecting makes a snapshot called nanocrew-docker-1 in your account, which nanos’ computers start from. It stays there when you disconnect.',
    },
};

export function hasKey({ needs_key, key }: PlaceCard): boolean {
    return !needs_key || key.from !== 'none';
}

export function keyText(card: PlaceCard): string {
    const { name, needs_key, key } = card;

    if (!needs_key) {
        return '';
    }

    if (card.setting_up) {
        return `${name} is getting ready for nanos’ computers. This takes a few minutes, and you can leave this page.`;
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

function where({ place, name }: Pick<PlaceCard, 'place' | 'name'>): string {
    return place === 'local' ? 'on this machine' : `at ${name}`;
}

/** What to know before nanos get their computers somewhere else. */
export function switchWarning(from: PlaceCard, to: PlaceCard): string {
    const start =
        to.computers > 0
            ? `Nanos go back to the computers they had ${where(to)}. One that had none gets an empty one.`
            : 'Every nano starts with an empty computer.';

    return from.computers > 0
        ? `${start} Files aren’t copied by themselves, but you can bring them over after. The computers ${where(from)} are stopped and kept with what’s on them, and you can switch back until you remove them.${whose(from)}`
        : start;
}

/** How far the files of a place's old computers are. */
export function filesText({ files }: PlaceCard): string {
    if (!files) {
        return '';
    }

    const { waiting, moving, done, gone, problem } = files;
    const all = waiting + moving + done;
    const lost = gone > 0 ? `${countComputers(gone)} no longer there.` : '';

    if (moving > 0) {
        return `Bringing files over: ${done} of ${all} done.`;
    }

    const brought =
        done > 0 || problem
            ? `Files brought over from ${done === all ? 'all' : `${done} of ${all}`}.`
            : '';

    return [brought, lost, problem].filter(Boolean).join(' ');
}

export function bringWarning(card: PlaceCard): string {
    return `This copies what’s in each nano’s workspace ${where(card)} to its computer now, which can take a while. A nano can’t work while its files are copied. Nothing is replaced: if there are files already, the old ones go in a folder next to them. The old computers stay as they are.`;
}

export function removeWarning(card: PlaceCard): string {
    const { files } = card;
    const lost = files?.waiting
        ? ` ${files.waiting === 1 ? 'One nano’s files weren’t' : `The files of ${files.waiting} nanos weren’t`} brought over.`
        : '';

    return `This deletes their files for good.${lost}${whose(card)} Nanos keep the computers they have now.`;
}

/** What to know about the files a nano has on the computers it had before. */
export function filesBefore({ state, computers }: FilesBefore): string {
    const left = computers.filter(({ brought }) => brought === null);
    const from = left
        .map(({ place, name }) => (place === 'local' ? 'this machine' : name))
        .join(' and ');

    switch (state) {
        case 'waiting':
            return `This nano also had a computer ${left.map(where).join(' and ')}. Its files there don’t come along by themselves.`;
        case 'in_line':
            return `In line to bring files over from ${from}. That starts once the nano is idle and others are done.`;
        case 'moving':
            return `Bringing files over from ${from}. The nano waits until that’s done.`;
        case 'done':
            return computers.map(outcome).join(' ');
    }
}

function outcome(old: OldComputer): string {
    if (old.brought === 'gone') {
        return `The computer it had ${where(old)} is gone, so nothing could be brought over from there.`;
    }

    if (old.brought === 'nothing') {
        return `There were no files on the computer it had ${where(old)}.`;
    }

    const files = `The files it had ${where(old)}`;

    return old.folder
        ? `${files} are in ${old.folder}, next to the others.`
        : `${files} were brought over.`;
}
