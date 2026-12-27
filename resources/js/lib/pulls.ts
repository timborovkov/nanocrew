import type { PullRequest } from '@/lib/types';

/** How it stands, in a word or two. */
export interface Stage {
    name: string;
    tone: 'plain' | 'busy' | 'good' | 'done' | 'warning' | 'bad';
    /** What else there is to know. */
    note?: string;
}

const PASSED = 'Actions passed';

/** What matters most about it comes first, because the card has room for one thing. */
export function stageOf(pull: PullRequest): Stage | undefined {
    const { state, checks, review, conflicts } = pull;

    switch (state) {
        case null:
            return undefined;
        case 'merged':
            return { name: 'Merged', tone: 'done' };
        case 'closed':
            return { name: 'Closed', tone: 'plain', note: 'Without merging' };
        case 'draft':
        case 'open':
    }

    const isDraft = state === 'draft';
    const note = isDraft ? 'Still a draft' : undefined;

    if (checks === 'failed') {
        return { name: 'Actions failed', tone: 'bad', note };
    }

    if (conflicts) {
        return { name: 'Has conflicts', tone: 'warning', note };
    }

    if (review === 'changes_requested') {
        return { name: 'Changes requested', tone: 'warning', note };
    }

    if (checks === 'running') {
        return { name: 'Actions running', tone: 'busy', note };
    }

    if (isDraft) {
        return { name: 'Draft', tone: 'plain', note: checks === 'passed' ? PASSED : undefined };
    }

    if (review === 'approved') {
        return { name: 'Approved', tone: 'good', note: checks === 'passed' ? PASSED : undefined };
    }

    return { name: 'Open', tone: 'plain', note: checks === 'passed' ? PASSED : undefined };
}

const SITES: Record<string, string> = {
    'github.com': 'GitHub',
    'gitlab.com': 'GitLab',
    'bitbucket.org': 'Bitbucket',
    'dev.azure.com': 'Azure DevOps',
    'codeberg.org': 'Codeberg',
};

/** Where it is, by the name people know or its address. */
export function siteOf(address: string): string {
    const { host } = new URL(address);

    return SITES[host] ?? host;
}

/** One line of what changed. Lines that went away have the number they had before. */
export interface ChangedLine {
    /** Its place among the others. */
    at: number;
    kind: 'added' | 'removed' | 'same' | 'gap';
    /** None for a gap between two parts of the file. */
    number?: number;
    text: string;
}

const PART = /^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@ ?(.*)$/;

/** The lines of a patch, as GitHub gives it for one file. */
export function changedLinesOf(patch: string): ChangedLine[] {
    const lines: ChangedLine[] = [];
    let [before, after] = [1, 1];
    const add = (line: Omit<ChangedLine, 'at'>) => lines.push({ at: lines.length, ...line });

    for (const whole of patch.replace(/\n$/, '').split('\n')) {
        // Windows ends its lines with one more character, which would show as a hidden one...
        const line = whole.replace(/\r$/, '');
        const [, from, to, heading = ''] = PART.exec(line) ?? [];
        const text = line.slice(1);

        if (from !== undefined && to !== undefined) {
            [before, after] = [Number(from), Number(to)];

            // Nothing is left out before the first line of a file...
            if (lines.length > 0 || after > 1) {
                add({ kind: 'gap', text: heading });
            }
        } else if (line.startsWith('+')) {
            add({ kind: 'added', number: after++, text });
        } else if (line.startsWith('-')) {
            add({ kind: 'removed', number: before++, text });
        } else if (!line.startsWith('\\')) {
            add({ kind: 'same', number: after++, text });
            before++;
        }
    }

    return lines;
}
