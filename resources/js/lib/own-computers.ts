import { shortTime } from '@/lib/time';

/** A computer of someone's own that they connected with nanocrew-link. */
export interface OwnComputer {
    id: number;
    name: string;
    system: string;
    runs_as: string;
    version: string;
    note: string;
    asks: boolean;
    all_nanos: boolean;
    nano_ids: number[];
    is_connected: boolean;
    /** Its owner stopped it there. */
    paused: boolean;
    /** When another program came with its key. */
    replaced_at: string | null;
    last_seen_at: string | null;
    /** How many commands run there now. */
    running: number;
}

/** How a computer is, in a line. */
export function howItIs(computer: OwnComputer, now?: Date): string {
    const { is_connected: isConnected, paused, running, last_seen_at: seen } = computer;

    if (!isConnected) {
        return seen ? `Not connected. Last seen ${shortTime(seen, now)}.` : 'Not connected yet.';
    }

    if (paused) {
        return 'Stopped there. To let nanos go on, run nanocrew-link resume on it.';
    }

    if (running > 0) {
        return `Connected. ${running === 1 ? '1 command runs' : `${running} commands run`} there now.`;
    }

    return 'Connected.';
}

/** The one that got connected since, if there is one. */
export function newComputer(before: number[], now: OwnComputer[]): OwnComputer | undefined {
    const known = new Set(before);

    return now.find(({ id }) => !known.has(id));
}

export type System = 'macos' | 'linux';

const CHECKS: Record<System, string> = {
    macos: 'shasum -a 256 --check --ignore-missing',
    linux: 'sha256sum --check --ignore-missing',
};

const RELEASES = 'https://github.com/timborovkov/nanocrew/releases/download';

/** Downloads the program that goes with this version, and only keeps it if its checksum is right. */
export function downloadCommand(system: System, version: string): string {
    const file = `nanocrew-link-${system}-$(uname -m)`;
    const from = `${RELEASES}/v${version}`;
    const sums = 'nanocrew-link-checksums.txt';

    const steps = [
        'cd "$(mktemp -d)"',
        `curl -fLO "${from}/${file}" -fLO "${from}/${sums}"`,
        `${CHECKS[system]} ${sums}`,
        'mkdir -p ~/.local/bin',
        `install -m 755 "${file}" ~/.local/bin/nanocrew-link`,
    ];

    // In a shell of its own, so theirs stays in the folder it's in...
    return `(${steps.join(' && ')})`;
}

export const PROGRAM = '~/.local/bin/nanocrew-link';
