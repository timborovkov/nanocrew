/** Whether shortcuts go with Cmd instead of Ctrl here. */
export function isMac(): boolean {
    return /Mac|iPhone|iPad/.test(navigator.platform);
}

/** Whether it's this letter's key. Keyboards for other alphabets have it where English ones do. */
export function isLetter(
    { key, code }: Pick<KeyboardEvent, 'key' | 'code'>,
    letter: string,
): boolean {
    return /^[a-z]$/i.test(key)
        ? key.toLowerCase() === letter
        : code === `Key${letter.toUpperCase()}`;
}
