/** Text someone is changing, and what it said when they started. */
export interface Edit {
    text: string;
    from: string;
    /** What's on its way to the server. It can show up as saved before the answer does. */
    sent?: string;
}

/** Keep what they typed, and remember what it started from. */
export function type(edit: Edit | null, saved: string, text: string): Edit {
    return { from: saved, ...edit, text };
}

export function isChanged({ text, from }: Edit): boolean {
    return text.trim() !== from.trim();
}

/** Whether someone else saved something different in the meantime. */
export function isStale(edit: Edit | null, saved: string): boolean {
    return (
        edit !== null &&
        saved !== edit.from &&
        saved.trim() !== edit.text.trim() &&
        saved.trim() !== edit.sent?.trim()
    );
}

/** What's left to save after `sent` was saved. They may have typed on while it was on its way. */
export function afterSave(edit: Edit | null, sent: string): Edit | null {
    return edit && edit.text !== sent ? { text: edit.text, from: sent.trim() } : null;
}
