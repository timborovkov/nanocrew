import { usePage } from '@inertiajs/react';

/**
 * Whether others in a nano's space use it too. A page about one nano says so for all of the page, and one with
 * several says it with each.
 */
export function useShared({ is_shared: isShared }: { is_shared?: boolean }): boolean {
    const page = usePage<{ isShared?: boolean }>().props;

    return isShared ?? page.isShared ?? false;
}
