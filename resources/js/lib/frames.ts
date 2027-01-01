import type { Save } from '@/lib/artifact-data';
import { readOffer } from '@/lib/artifact-messages';
import type { Offer } from '@/lib/artifact-messages';
import { readProblem } from '@/lib/artifact-problems';
import type { Problem } from '@/lib/artifact-problems';
import { readPicked } from '@/lib/comments';
import type { Spot } from '@/lib/comments';
import { keep, kept } from '@/lib/kept';

/** The empty frame that shows HTML. The server says there what it may do, so it never comes from elsewhere. */
export const FRAME = '/p/frame';

/**
 * What the frame may do besides. Never `allow-same-origin`, or a nano's script could do anything here that the
 * person looking at it can.
 */
export const SANDBOX = 'allow-scripts allow-forms allow-modals';

const RUNNING = 'running-html';

/**
 * What ran when this tab was last here, if it never got to say that it stopped. Then it may have frozen the
 * tab, and would do that again.
 */
let suspect = kept('sessionStorage', RUNNING) || null;

export function mayHaveFrozen(id: string): boolean {
    return suspect === id;
}

/** Remember that something runs, for as long as someone can see it. Phones end tabs in the background by themselves. */
export function whileRunning(id: string): () => void {
    const say = () =>
        keep('sessionStorage', RUNNING, document.visibilityState === 'visible' ? id : '');
    const forget = () => keep('sessionStorage', RUNNING, '');

    suspect = null;
    say();
    document.addEventListener('visibilitychange', say);
    window.addEventListener('pageshow', say);
    window.addEventListener('pagehide', forget);

    return () => {
        document.removeEventListener('visibilitychange', say);
        window.removeEventListener('pageshow', say);
        window.removeEventListener('pagehide', forget);
        forget();
    };
}

/** What a frame has to say. It's a stranger's word, whatever it is. */
type FromFrame =
    | { kind: 'ready' }
    | { kind: 'link'; address: string }
    | { kind: 'save'; save: Save }
    | { kind: 'problem'; problem: Problem }
    | { kind: 'offer'; offer: Offer }
    /** What's selected in there, or nothing any more. */
    | { kind: 'picked'; spot?: Spot };

export function readFrame(data: unknown, here: string): FromFrame | undefined {
    if (typeof data !== 'object' || data === null) {
        return undefined;
    }

    if ('ready' in data) {
        return { kind: 'ready' };
    }

    if ('save' in data) {
        const save = readSave(data.save);

        return save && { kind: 'save', save };
    }

    if ('problem' in data) {
        const problem = readProblem(data.problem);

        return problem && { kind: 'problem', problem };
    }

    if ('offer' in data) {
        const offer = readOffer(data.offer);

        return offer && { kind: 'offer', offer };
    }

    if ('picked' in data) {
        return { kind: 'picked', spot: readPicked(data.picked) };
    }

    const link = 'link' in data && typeof data.link === 'string' ? data.link : '';

    if (link.length > 2000 || !URL.canParse(link)) {
        return undefined;
    }

    const { protocol, origin, href } = new URL(link);

    // A link to a file beside it leads nowhere, because there's only the one...
    return ['https:', 'http:', 'mailto:'].includes(protocol) && origin !== here
        ? { kind: 'link', address: href }
        : undefined;
}

/** What an artifact wants to save. The server says whether it may. */
function readSave(save: unknown): Save | undefined {
    if (typeof save !== 'object' || save === null) {
        return undefined;
    }

    const { id, scope, key, value, version, isKept } = save as Record<string, unknown>;
    const isCount = (number: unknown) => Number.isSafeInteger(number) && Number(number) >= 0;

    if (
        !isCount(id) ||
        (scope !== 'shared' && scope !== 'mine') ||
        typeof key !== 'string' ||
        key.length > 200 ||
        // No JSON on the server can hold half an emoji, so everything sent with it would fail...
        !key.isWellFormed() ||
        (value !== null && (typeof value !== 'string' || value.length > 64 * 1024)) ||
        (version !== undefined && !isCount(version))
    ) {
        return undefined;
    }

    return {
        id: Number(id),
        scope,
        key,
        value,
        version: version as number | undefined,
        ...(isKept === true && { isKept }),
    };
}

/** Start it again, such as after what it remembers was deleted. It asks for its source once more. */
export function restartArtifact(): void {
    const frame = document.querySelector<HTMLIFrameElement>('iframe[data-artifact]');

    if (frame) {
        frame.src = FRAME;
    }
}

/** Print what's in the frame, if there is one, and not the little of it that fits on the screen. */
export function printArtifact(): void {
    const frame = document.querySelector<HTMLIFrameElement>('iframe[data-artifact]');

    if (frame) {
        frame.contentWindow?.postMessage({ print: true }, '*');
    } else {
        window.print();
    }
}
