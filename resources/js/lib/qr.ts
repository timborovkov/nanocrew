/** A QR code to draw: how many modules it's wide, and all the dark ones as one path. */
export interface Outline {
    size: number;
    path: string;
}

/** Drawn here, so nobody else hears where someone's Nanocrew is. */
export async function outlineOf(text: string): Promise<Outline> {
    const { encode } = await import('uqr');
    // Readers need four empty modules around it...
    const { size, data } = encode(text, { ecc: 'M', border: 4 });
    const path = data
        .flatMap((row, y) => row.map((isDark, x) => (isDark ? `M${x} ${y}h1v1h-1z` : '')))
        .join('');

    return { size, path };
}
