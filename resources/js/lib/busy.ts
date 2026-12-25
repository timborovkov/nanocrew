import { router } from '@inertiajs/react';

import { isDictating } from '@/lib/dictation';
import { currentVoiceChat } from '@/lib/voice-chat';
import { holdsFiles, readDraft } from '@/lib/drafts';
import { MESSAGE_BOX } from '@/lib/message';
import { isSharing } from '@/lib/share';

/** What someone is in the middle of, next to the messages they're writing. */
export interface Work {
    /** The page they're on. */
    path: string;
    /** The last page where they filled in or chose something, other than a message. */
    touched?: string;
    /** Whether something covers the page. */
    dialog: boolean;
    /** Whether a panel or a menu is open. */
    panel: boolean;
    /** How many things are on their way to the server. */
    running: number;
}

const CHOICE = '[role=radio], [role=checkbox], [role=switch], [role=option]';

let touched: string | undefined;
let running = 0;

/** Called once, before the first page. */
export function watchWork(): void {
    const touch = ({ target }: Event) => {
        // A message and its files are in the drafts...
        if (
            target instanceof Element &&
            !target.closest('form')?.querySelector(`#${MESSAGE_BOX}`)
        ) {
            touched = window.location.pathname;
        }
    };

    document.addEventListener('input', touch, true);
    document.addEventListener('change', touch, true);
    document.addEventListener(
        'click',
        (event) => event.target instanceof Element && event.target.closest(CHOICE) && touch(event),
        true,
    );

    router.on('start', ({ detail: { visit } }) => {
        running += visit.method === 'get' ? 0 : 1;
    });
    router.on('finish', ({ detail: { visit } }) => {
        running -= visit.method === 'get' ? 0 : 1;
    });
}

export function currentWork(): Work {
    const has = (selector: string) => document.querySelector(selector) !== null;

    return {
        path: window.location.pathname,
        touched,
        dialog: has('[role=dialog], [role=alertdialog]'),
        panel: has('aside, [role=menu], [role=listbox]'),
        running,
    };
}

/** Whether they can be taken to another page. A chat keeps its words then, but lets go of its files. */
export function mayLeave(work: Work): boolean {
    return (
        work.touched !== work.path &&
        !work.dialog &&
        work.running === 0 &&
        !isDictating() &&
        !currentVoiceChat() &&
        !holdsFiles()
    );
}

/** Whether they aren't in the middle of anything, not even of reading something or writing a message. */
export function isIdle(work: Work): boolean {
    return mayLeave(work) && !work.panel && readDraft(work.path).text === '';
}

/**
 * Whether the page can be loaded again without asking. Only a chat where nothing is going on: other
 * pages may show something once, or hold a choice that can't be seen from here.
 */
export function mayReload(work: Work): boolean {
    return (
        /^\/(nanos|groups)\/\d+$/.test(work.path) &&
        isIdle(work) &&
        // What's shared may only be here by now...
        !isSharing()
    );
}
