/** The token in the part of an invite link after the #, if there is one. */
export function tokenIn(hash: string): string | null {
    const token = hash.replace(/^#/, '');

    return /^[A-Za-z0-9]{20,100}$/.test(token) ? token : null;
}
