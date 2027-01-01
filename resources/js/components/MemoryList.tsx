import { router, useForm, usePage } from '@inertiajs/react';
import { PencilIcon, Trash2Icon } from 'lucide-react';
import { useState } from 'react';
import type { FormEvent, MouseEvent } from 'react';

import Field from '@/components/Field';
import {
    AlertDialog,
    AlertDialogAction,
    AlertDialogCancel,
    AlertDialogContent,
    AlertDialogDescription,
    AlertDialogFooter,
    AlertDialogHeader,
    AlertDialogTitle,
    AlertDialogTrigger,
} from '@/components/ui/alert-dialog';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Textarea } from '@/components/ui/textarea';
import { listMemories } from '@/lib/memory';
import { reveal } from '@/lib/reveal';
import { inBackground } from '@/lib/saves';
import { shortTime } from '@/lib/time';
import { orToast } from '@/lib/toasts';
import type { Memory, SharedProps } from '@/lib/types';
import { replace, takeFocus } from '@/lib/focus';

const MAX_CHARS = 1000;
/** With fewer, they're all in sight anyway. */
const SEARCH_FROM = 6;

interface Props {
    memories: Memory[];
    /** Where a new entry is posted. */
    action: string;
}

/** Memory entries to search, add, edit and delete. */
export default function MemoryList({ memories, action }: Props) {
    const [query, setQuery] = useState('');
    const [editing, setEditing] = useState<Memory[]>([]);
    const found = listMemories(memories, query, editing);

    function stopEditing(memory: Memory) {
        replace(
            () => setEditing((open) => open.filter(({ id }) => id !== memory.id)),
            () => document.getElementById(`memory-${memory.id}`),
        );
    }

    return (
        <div className="space-y-4">
            <AddMemory action={action} />
            {(memories.length >= SEARCH_FROM || query !== '') && (
                <Input
                    type="search"
                    aria-label="Search memory"
                    placeholder="Search memory"
                    value={query}
                    onChange={(event) => setQuery(event.target.value)}
                />
            )}
            {found.length === 0 && (
                <p className="py-6 text-center text-body text-muted-foreground">
                    {memories.length === 0 ? 'Nothing saved yet.' : 'Nothing matches.'}
                </p>
            )}
            <ul className="space-y-2">
                {found.map(({ memory, gone }) => (
                    <li
                        key={memory.id}
                        id={`memory-${memory.id}`}
                        // Takes the focus when the button that had it goes away...
                        tabIndex={-1}
                        className="rounded-xl border bg-card p-3 outline-none focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50"
                    >
                        {editing.some(({ id }) => id === memory.id) ? (
                            <EditMemory
                                memory={memory}
                                gone={gone}
                                action={action}
                                onClose={() => stopEditing(memory)}
                            />
                        ) : (
                            <Entry
                                memory={memory}
                                onEdit={() => setEditing((open) => [...open, memory])}
                            />
                        )}
                    </li>
                ))}
            </ul>
        </div>
    );
}

function AddMemory({ action }: { action: string }) {
    const { data, setData, post, processing, errors, reset } = useForm({ text: '' });

    function add(event: FormEvent) {
        event.preventDefault();
        post(action, { ...inBackground, onSuccess: () => reset() });
    }

    return (
        <form autoComplete="off" onSubmit={add} className="space-y-2">
            <Field
                label="Add something to remember"
                hint="No passwords or keys. Logins for websites go in Settings, under Keychain, and keys for services under Apps."
                error={errors.text}
            >
                {(control) => (
                    <Textarea
                        {...control}
                        value={data.text}
                        rows={2}
                        maxLength={MAX_CHARS}
                        placeholder="I write dates as day, month, year."
                        onChange={(event) => setData('text', event.target.value)}
                    />
                )}
            </Field>
            <Button
                type="submit"
                variant="secondary"
                disabled={processing || data.text.trim() === ''}
            >
                Add
            </Button>
        </form>
    );
}

function Entry({ memory, onEdit }: { memory: Memory; onEdit: () => void }) {
    const author = useAuthor(memory);

    return (
        <>
            <p className="text-body break-words whitespace-pre-wrap">{reveal(memory.text)}</p>
            {memory.unchecked && <Unchecked memory={memory} />}
            <div className="mt-1 flex items-center gap-1">
                <p className="min-w-0 flex-1 truncate text-label text-muted-foreground">
                    {author} ·{' '}
                    <time dateTime={memory.updated_at}>{shortTime(memory.updated_at)}</time>
                </p>
                <Button
                    variant="ghost"
                    size="icon-sm"
                    aria-label="Edit"
                    className="text-muted-foreground"
                    onClick={onEdit}
                >
                    <PencilIcon />
                </Button>
                <DeleteMemory memory={memory} />
            </div>
        </>
    );
}

/** Keeping it as it is counts as the owner's word, just like editing it. */
function Unchecked({ memory }: { memory: Memory }) {
    const { transform, patch, processing } = useForm({});

    function keep(event: MouseEvent<HTMLButtonElement>) {
        const entry = event.currentTarget.closest('li');

        transform(() => ({ text: memory.text, seen: memory.text }));
        patch(`/memories/${memory.id}`, { ...inBackground, onSuccess: () => entry?.focus() });
    }

    return (
        <div className="mt-2 flex flex-wrap items-center gap-2 rounded-lg bg-muted px-3 py-2">
            <p className="min-w-48 flex-1 text-body-sm text-muted-foreground">
                {memory.by_owner
                    ? 'Nobody has checked this yet. It came with an import.'
                    : 'Nobody checked this. The nano saved it after reading something from outside, such as a web page, or from someone else.'}
            </p>
            <Button variant="secondary" size="sm" disabled={processing} onClick={keep}>
                Looks right
            </Button>
        </div>
    );
}

/** Who wrote it last. */
function useAuthor({ by_owner, writer, author_id }: Memory): string {
    const { crew, archived } = usePage<SharedProps>().props;

    if (by_owner) {
        return writer ?? 'You';
    }

    const nano =
        [...crew, ...archived].find(({ id }) => id === author_id)?.name ?? 'A deleted nano';

    return writer ? `${nano}, for ${writer}` : nano;
}

interface EditMemoryProps {
    memory: Memory;
    /** Whether it was deleted in the meantime. Saving then adds it again. */
    gone: boolean;
    action: string;
    onClose: () => void;
}

function EditMemory({ memory, gone, action, onClose }: EditMemoryProps) {
    const { data, setData, patch, post, processing, errors } = useForm({
        text: memory.text,
        // Stays what it was when they started, so the server can tell if it changed since...
        seen: memory.text,
    });

    function save(event: FormEvent) {
        event.preventDefault();

        if (gone) {
            post(action, { ...inBackground, onSuccess: onClose });
        } else {
            patch(`/memories/${memory.id}`, {
                ...inBackground,
                onSuccess: onClose,
                // Just deleted, and the feed is about to say so...
                onHttpException: ({ status }) => status !== 404,
            });
        }
    }

    return (
        <form autoComplete="off" onSubmit={save} className="space-y-2">
            <Field label="Edit" error={errors.text}>
                {(control) => (
                    <Textarea
                        {...control}
                        ref={takeFocus}
                        value={data.text}
                        maxLength={MAX_CHARS}
                        required
                        onChange={(event) => setData('text', event.target.value)}
                    />
                )}
            </Field>
            {gone && (
                <p role="status" className="text-body-sm text-muted-foreground">
                    This was deleted while you were editing. Saving adds it again.
                </p>
            )}
            <div className="flex gap-2">
                <Button type="submit" size="sm" disabled={processing}>
                    Save
                </Button>
                <Button type="button" size="sm" variant="ghost" onClick={onClose}>
                    Cancel
                </Button>
            </div>
        </form>
    );
}

function DeleteMemory({ memory }: { memory: Memory }) {
    return (
        <AlertDialog>
            <AlertDialogTrigger
                render={<Button variant="destructive-ghost" size="icon-sm" aria-label="Delete" />}
            >
                <Trash2Icon />
            </AlertDialogTrigger>
            <AlertDialogContent>
                <AlertDialogHeader>
                    <AlertDialogTitle>Delete this from memory?</AlertDialogTitle>
                    <AlertDialogDescription className="line-clamp-4">
                        {memory.text}
                    </AlertDialogDescription>
                </AlertDialogHeader>
                <AlertDialogFooter>
                    <AlertDialogCancel>Cancel</AlertDialogCancel>
                    <AlertDialogAction
                        variant="destructive"
                        onClick={() =>
                            router.delete(`/memories/${memory.id}`, {
                                ...inBackground,
                                ...orToast,
                                optimistic: (props) => ({
                                    memories: (props.memories as Memory[]).filter(
                                        ({ id }) => id !== memory.id,
                                    ),
                                }),
                            })
                        }
                    >
                        Delete
                    </AlertDialogAction>
                </AlertDialogFooter>
            </AlertDialogContent>
        </AlertDialog>
    );
}
