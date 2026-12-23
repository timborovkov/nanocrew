/** Whether this is the whole address ChatGPT sends people to after signing in. */
export function isReturnAddress(text: string): boolean {
    const address = text.trim();
    let url: URL;

    // Two pasted after each other...
    if (address.split('://').length > 2) {
        return false;
    }

    try {
        // Some browsers leave the start off when it's copied...
        url = new URL(address.includes('://') ? address : `http://${address}`);
    } catch {
        return false;
    }

    const { protocol, hostname, pathname, searchParams: said } = url;

    return (
        protocol === 'http:' &&
        hostname === '127.0.0.1' &&
        pathname === '/auth/callback' &&
        Boolean(said.get('error') || (said.get('code') && said.get('state')))
    );
}
