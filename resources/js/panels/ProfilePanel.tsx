import { router, usePage } from '@inertiajs/react';
import { ArchiveIcon, ArchiveRestoreIcon, EllipsisIcon, Trash2Icon } from 'lucide-react';
import { useId, useState } from 'react';
import type { KeyboardEvent } from 'react';

import Glyph from '@/components/Glyph';
import LookPicker from '@/components/LookPicker';
import NanoModel from '@/components/models/NanoModel';
import {
    AlertDialog,
    AlertDialogAction,
    AlertDialogCancel,
    AlertDialogContent,
    AlertDialogDescription,
    AlertDialogFooter,
    AlertDialogHeader,
    AlertDialogTitle,
} from '@/components/ui/alert-dialog';
import { Button } from '@/components/ui/button';
import {
    DropdownMenu,
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { Label } from '@/components/ui/label';
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/popover';
import { Switch } from '@/components/ui/switch';
import { Textarea } from '@/components/ui/textarea';
import { afterSave, isChanged, isStale, type } from '@/lib/edit';
import type { Edit } from '@/lib/edit';
import type { Nano, SharedProps } from '@/lib/types';
import { cn } from '@/lib/utils';

const stay = { preserveScroll: true, preserveState: true };

/** Everything here saves by itself: a choice at once, a text when they leave it. */
export default function ProfilePanel({ nano }: { nano: Nano }) {
    const url = `/nanos/${nano.id}`;

    return (
        <div className="relative space-y-6 p-4">
            <div className="absolute top-3 right-3">
                <MoreActions nano={nano} />
            </div>
            <div className="flex flex-col items-center pt-2">
                <Popover>
                    <PopoverTrigger
                        aria-label="Change look"
                        className="mb-3 rounded-2xl p-2 outline-none hover:bg-accent focus-visible:ring-3 focus-visible:ring-ring/50"
                    >
                        <Glyph seed={nano.glyph} color={nano.color} className="size-19" />
                    </PopoverTrigger>
                    <PopoverContent>
                        <LookPicker
                            color={nano.color}
                            glyph={nano.glyph}
                            onPick={(look) => router.patch(url, look, stay)}
                        />
                    </PopoverContent>
                </Popover>
                <InlineText
                    nano={nano}
                    field="name"
                    label="Name"
                    maxLength={60}
                    className="text-heading3 font-medium"
                />
                <InlineText
                    nano={nano}
                    field="role"
                    label="Role"
                    maxLength={80}
                    placeholder="Add a role"
                    className="text-body text-muted-foreground"
                />
            </div>
            <div className="flex items-center justify-between gap-4 rounded-xl bg-card px-4 py-3">
                <Label htmlFor="auto-approve">Run commands without asking me</Label>
                <Switch
                    id="auto-approve"
                    checked={nano.auto_approve}
                    onCheckedChange={(checked) =>
                        router.patch(url, { auto_approve: checked }, stay)
                    }
                />
            </div>
            <NanoModel nano={nano} />
            <Instructions nano={nano} />
        </div>
    );
}

type TextField = 'name' | 'role' | 'job';

/**
 * One text of the profile, saved when they leave it.
 *
 * It's sent with what it said when they started, so the server can refuse to overwrite a newer one.
 */
function useProfileText(nano: Nano, field: TextField) {
    const saved = nano[field];
    const [edit, setEdit] = useState<Edit | null>(null);
    const [error, setError] = useState<string>();
    const stale = isStale(edit, saved);

    function save() {
        if (!edit || stale) {
            return;
        }

        if (!isChanged(edit)) {
            setEdit(null);
            setError(undefined);

            return;
        }

        const sent = edit.text;

        router.patch(
            `/nanos/${nano.id}`,
            { [field]: sent, seen: edit.from },
            {
                ...stay,
                onSuccess: () => {
                    setEdit((current) => afterSave(current, sent));
                    setError(undefined);
                },
                onError: (errors) => setError(errors[field]),
            },
        );
    }

    return {
        value: edit?.text ?? saved,
        change: (text: string) => setEdit(type(edit, saved, text)),
        save,
        error: stale ? 'This changed while you were editing.' : error,
        /** Drop what they typed and show what's saved. */
        reset: () => {
            setEdit(null);
            setError(undefined);
        },
    };
}

interface InlineTextProps {
    nano: Nano;
    field: TextField;
    label: string;
    maxLength: number;
    placeholder?: string;
    className: string;
}

function InlineText({ nano, field, label, maxLength, placeholder, className }: InlineTextProps) {
    const id = useId();
    const { value, change, save, error, reset } = useProfileText(nano, field);

    function leaveOnEnter(event: KeyboardEvent<HTMLInputElement>) {
        if (event.key === 'Enter' && !event.nativeEvent.isComposing) {
            event.currentTarget.blur();
        }
    }

    return (
        <>
            <input
                aria-label={label}
                aria-invalid={Boolean(error)}
                aria-describedby={error && id}
                value={value}
                maxLength={maxLength}
                placeholder={placeholder}
                onChange={(event) => change(event.target.value)}
                onBlur={save}
                onKeyDown={leaveOnEnter}
                className={cn(
                    'w-full rounded-lg bg-transparent px-2 py-1 text-center outline-none placeholder:text-muted-foreground hover:bg-accent focus-visible:bg-accent focus-visible:ring-3 focus-visible:ring-ring/50',
                    className,
                )}
            />
            {error && <Problem id={id} text={error} onReload={reset} />}
        </>
    );
}

function Instructions({ nano }: { nano: Nano }) {
    const id = useId();
    const { value, change, save, error, reset } = useProfileText(nano, 'job');

    return (
        <div className="space-y-1.5">
            <Label htmlFor={id}>Instructions</Label>
            <Textarea
                id={id}
                value={value}
                maxLength={20000}
                placeholder={`What should ${nano.name} do, and how?`}
                aria-invalid={Boolean(error)}
                aria-describedby={error && `${id}-note`}
                onChange={(event) => change(event.target.value)}
                onBlur={save}
                className="min-h-40"
            />
            {error && <Problem id={`${id}-note`} text={error} onReload={reset} />}
        </div>
    );
}

function Problem({ id, text, onReload }: { id: string; text: string; onReload: () => void }) {
    return (
        <p id={id} role="alert" className="flex items-center gap-2 text-body-sm text-destructive">
            <span className="flex-1">{text}</span>
            <Button variant="secondary" size="xs" onClick={onReload}>
                Show saved
            </Button>
        </p>
    );
}

function MoreActions({ nano }: { nano: Nano }) {
    const [deleting, setDeleting] = useState(false);
    // Both need it to be idle, and the server refuses them until it is...
    const working = usePage<SharedProps>().props.crew.some(
        ({ id, status }) => id === nano.id && status === 'working',
    );
    const archive = `/nanos/${nano.id}/archive`;

    return (
        <>
            <DropdownMenu>
                <DropdownMenuTrigger
                    render={<Button variant="ghost" size="icon" aria-label="More actions" />}
                >
                    <EllipsisIcon />
                </DropdownMenuTrigger>
                <DropdownMenuContent align="end" className="w-40">
                    {nano.archived_at ? (
                        <DropdownMenuItem onClick={() => router.delete(archive, stay)}>
                            <ArchiveRestoreIcon />
                            Restore
                        </DropdownMenuItem>
                    ) : (
                        <DropdownMenuItem
                            disabled={working}
                            onClick={() => router.post(archive, {}, stay)}
                        >
                            <ArchiveIcon />
                            Archive
                        </DropdownMenuItem>
                    )}
                    <DropdownMenuItem
                        disabled={working}
                        variant="destructive"
                        onClick={() => setDeleting(true)}
                    >
                        <Trash2Icon />
                        Delete
                    </DropdownMenuItem>
                </DropdownMenuContent>
            </DropdownMenu>
            <DeleteNano nano={nano} open={deleting} onOpenChange={setDeleting} />
        </>
    );
}

interface DeleteNanoProps {
    nano: Nano;
    open: boolean;
    onOpenChange: (open: boolean) => void;
}

function DeleteNano({ nano, open, onOpenChange }: DeleteNanoProps) {
    const id = useId();
    const [keepMemory, setKeepMemory] = useState(false);

    return (
        <AlertDialog open={open} onOpenChange={onOpenChange}>
            <AlertDialogContent>
                <AlertDialogHeader>
                    <AlertDialogTitle>Delete {nano.name}?</AlertDialogTitle>
                    <AlertDialogDescription>
                        This deletes its chat and all the files on its computer. You can’t undo it.
                    </AlertDialogDescription>
                </AlertDialogHeader>
                <div className="flex items-center justify-between gap-4">
                    <Label htmlFor={id}>Move its memory to shared memory</Label>
                    <Switch id={id} checked={keepMemory} onCheckedChange={setKeepMemory} />
                </div>
                <AlertDialogFooter>
                    <AlertDialogCancel>Cancel</AlertDialogCancel>
                    <AlertDialogAction
                        variant="destructive"
                        onClick={() =>
                            router.delete(`/nanos/${nano.id}`, {
                                data: { keep_memory: keepMemory },
                            })
                        }
                    >
                        Delete nano
                    </AlertDialogAction>
                </AlertDialogFooter>
            </AlertDialogContent>
        </AlertDialog>
    );
}
