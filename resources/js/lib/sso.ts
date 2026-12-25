/** How many people, in words. */
export function people(count: number): string {
    return count === 1 ? '1 person' : `${count.toLocaleString('en')} people`;
}

/** Who couldn't log in any more without the provider. */
export function noPassword(count: number): string {
    return count === 0
        ? ''
        : `${people(count)} here ${count === 1 ? 'has' : 'have'} no password, so have them set one in Settings, under Login, first.`;
}
