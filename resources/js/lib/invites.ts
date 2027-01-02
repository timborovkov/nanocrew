/** The token in the part of an invite link after the #, if there is one. */
export function tokenIn(hash: string): string | null {
    const token = hash.replace(/^#/, '');

    return /^[A-Za-z0-9]{20,100}$/.test(token) ? token : null;
}

/** Where a link for guests leads on this site, from what someone pasted. Nothing else is one. */
export function guestLinkIn(text: string, origin: string): string | undefined {
    const link = URL.canParse(text.trim()) ? new URL(text.trim()) : undefined;
    const isOurs = link?.origin === origin && /^\/guest\/\d+\/join$/.test(link.pathname);

    return isOurs && tokenIn(link.hash) ? link.pathname + link.hash : undefined;
}
