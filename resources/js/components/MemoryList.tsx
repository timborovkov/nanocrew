import { router, useForm, usePage } from '@inertiajs/react';
import { PencilIcon, Trash2Icon } from 'lucide-react';
import { useState } from 'react';
import type { FormEvent } from 'react';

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
import { searchMemories } from '@/lib/memory';
import { shortTime } from '@/lib/time';
import type { Memory, SharedProps } from '@/lib/types';

const MAX_CHARS = 1000;
const stay = { preserveScroll: true, preserveState: true };

interface Props {
    memories: Memory[];
    /** Where a new entry is posted. */
    action: string;
}

/** Memory entries to search, add, edit and delete. */
export default function MemoryList({ memories, action }: Props) {
    const [query, setQuery] = useState('');
    const found = searchMemories(memories, query);

    return (
        <div className="space-y-4">
            <AddMemory action={action} />
            {memories.length > 0 && (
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
                {found.map((memory) => (
                    <li key={memory.id} className="rounded-xl border bg-card p-3">
                        <Entry memory={memory} />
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
        post(action, { ...stay, onSuccess: () => reset() });
    }

    return (
        <form onSubmit={add} className="space-y-2">
            <Field label="Add something to remember" error={errors.text}>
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

function Entry({ memory }: { memory: Memory }) {
    const [editing, setEditing] = useState(false);
    const author = useAuthor(memory);

    if (editing) {
        return <EditMemory memory={memory} onClose={() => setEditing(false)} />;
    }

    return (
        <>
            <p className="text-body break-words whitespace-pre-wrap">{memory.text}</p>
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
                    onClick={() => setEditing(true)}
                >
                    <PencilIcon />
                </Button>
                <DeleteMemory memory={memory} />
            </div>
        </>
    );
}

/** Who wrote it last. */
function useAuthor({ by_owner, author_id }: Memory): string {
    const { crew, archived } = usePage<SharedProps>().props;

    if (by_owner) {
        return 'You';
    }

    return [...crew, ...archived].find(({ id }) => id === author_id)?.name ?? 'A deleted nano';
}

function EditMemory({ memory, onClose }: { memory: Memory; onClose: () => void }) {
    const { data, setData, patch, processing, errors } = useForm({
        text: memory.text,
        // Stays what it was when they started, so the server can tell if it changed since...
        seen: memory.text,
    });

    function save(event: FormEvent) {
        event.preventDefault();
        patch(`/memories/${memory.id}`, { ...stay, onSuccess: onClose });
    }

    return (
        <form onSubmit={save} className="space-y-2">
            <Field label="Edit" error={errors.text}>
                {(control) => (
                    <Textarea
                        {...control}
                        value={data.text}
                        maxLength={MAX_CHARS}
                        required
                        onChange={(event) => setData('text', event.target.value)}
                    />
                )}
            </Field>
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
                    <AlertDialogDescription className="line-clamp-4 break-words">
                        {memory.text}
                    </AlertDialogDescription>
                </AlertDialogHeader>
                <AlertDialogFooter>
                    <AlertDialogCancel>Cancel</AlertDialogCancel>
                    <AlertDialogAction
                        variant="destructive"
                        onClick={() => router.delete(`/memories/${memory.id}`, stay)}
                    >
                        Delete
                    </AlertDialogAction>
                </AlertDialogFooter>
            </AlertDialogContent>
        </AlertDialog>
    );
}
