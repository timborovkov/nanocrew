/** Text someone is changing, and what it said when they started. */
export interface Edit {
    text: string;
    from: string;
}

/** Keep what they typed, and remember what it started from. */
export function type(edit: Edit | null, saved: string, text: string): Edit {
    return { text, from: edit?.from ?? saved };
}

export function isChanged({ text, from }: Edit): boolean {
    return text.trim() !== from.trim();
}

/** Whether someone else saved something different in the meantime. */
export function isStale(edit: Edit | null, saved: string): boolean {
    return edit !== null && saved !== edit.from && saved.trim() !== edit.text.trim();
}

/** What's left to save after `sent` was saved. They may have typed on while it was on its way. */
export function afterSave(edit: Edit | null, sent: string): Edit | null {
    return edit && edit.text !== sent ? { text: edit.text, from: sent.trim() } : null;
}
