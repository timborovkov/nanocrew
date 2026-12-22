/** Copy text. Returns whether it worked. */
export async function copyText(text: string): Promise<boolean> {
    try {
        await navigator.clipboard.writeText(text);

        return true;
    } catch {
        return copySelection(text);
    }
}

/** Browsers only offer the clipboard on HTTPS and localhost, and Nanocrew often runs on neither. */
function copySelection(text: string): boolean {
    const field = document.createElement('textarea');
    const focused = document.activeElement;

    field.value = text;
    field.readOnly = true;
    field.style.position = 'fixed';
    field.style.opacity = '0';
    document.body.append(field);
    field.select();

    const copied = document.execCommand('copy');

    field.remove();

    if (focused instanceof HTMLElement) {
        focused.focus();
    }

    return copied;
}
