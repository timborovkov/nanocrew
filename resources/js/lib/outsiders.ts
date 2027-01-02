/** Whether an address is for people without an account: a page with a public link, or an artifact for guests. */
export function isForOutsiders(path: string): boolean {
    return path.startsWith('/p/') || isForGuests(path);
}

/** Someone who joined one artifact, and may use it. */
export function isForGuests(path: string): boolean {
    return path.startsWith('/guest/');
}
