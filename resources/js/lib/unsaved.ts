import type { ReloadOptions } from '@inertiajs/core';
import { router } from '@inertiajs/react';

const NAME = 'saved';

/** Whether the page has something newer than what's saved for going back to it. */
let isUnsaved = false;
/** Which page is on screen. */
let shown: string | undefined;

/** Called once, before the first page. */
export function watchLeaving(): void {
    const look = ({ detail: { page } }: { detail: { page: { component: string } } }) => {
        shown = page.component;
    };

    router.on('navigate', look);
    router.on('beforeUpdate', look);
    router.on('before', ({ detail: { visit } }) => {
        if (isUnsaved && !visit.async) {
            isUnsaved = false;
            // Saves all of the page, before the next one takes its place...
            router.remember(true, NAME);
        }
    });
}

/**
 * Load some props again, without saving the page for going back. For that, Inertia copies all of it, encrypts
 * it and hands it to the browser. In a long chat that takes longer than all else together, and nobody sees a
 * letter they type meanwhile. So it's done once, as they leave.
 */
export function reloadUnsaved(options: ReloadOptions): void {
    let isAnother = false;

    router.reload({
        ...options,
        preserveUrl: true,
        onBeforeUpdate: (page) => {
            isAnother = shown !== undefined && page.component !== shown;
            options.onBeforeUpdate?.(page);
        },
        onSuccess: (page) => {
            isUnsaved = true;

            // Such as the one to log in, which came without its address...
            if (isAnother) {
                router.visit(window.location.href, { replace: true });
            }

            return options.onSuccess?.(page);
        },
    });
}
