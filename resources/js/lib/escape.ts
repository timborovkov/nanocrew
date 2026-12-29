/** Close whatever is on top, the way the keyboard does. */
export function pressEscape(): void {
    const escape = { key: 'Escape', bubbles: true, cancelable: true };

    document.activeElement?.dispatchEvent(new KeyboardEvent('keydown', escape));
}
