import type { QueuedMessage } from '@/lib/types';

/** A queued message that's being changed, and what it would say. */
export interface Edit {
    message: QueuedMessage;
    text: string;
}

const NONE: Edit[] = [];

// Kept outside the page, by the chat's address, so nothing is lost by a look at another chat...
const edits = new Map<string, Edit[]>();
const listeners = new Set<() => void>();

export function subscribe(listener: () => void): () => void {
    listeners.add(listener);

    return () => listeners.delete(listener);
}

/** For when someone logs out, because the next one here may be someone else. */
export function forgetEdits(): void {
    edits.clear();
    listeners.forEach((listener) => listener());
}

export function readEdits(chat: string): Edit[] {
    return edits.get(chat) ?? NONE;
}

function save(chat: string, next: Edit[]): void {
    edits.set(chat, next);
    listeners.forEach((listener) => listener());
}

export function startEdit(chat: string, message: QueuedMessage): void {
    if (!readEdits(chat).some((edit) => edit.message.id === message.id)) {
        save(chat, [...readEdits(chat), { message, text: message.text }]);
    }
}

export function writeEdit(chat: string, id: number, text: string): void {
    save(
        chat,
        readEdits(chat).map((edit) => (edit.message.id === id ? { ...edit, text } : edit)),
    );
}

export function endEdit(chat: string, id: number): void {
    save(
        chat,
        readEdits(chat).filter(({ message }) => message.id !== id),
    );
}
