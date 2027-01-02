import { Link, router, usePage } from '@inertiajs/react';
import {
    AppWindowIcon,
    EllipsisIcon,
    PencilIcon,
    PinIcon,
    PinOffIcon,
    Trash2Icon,
} from 'lucide-react';
import { useState } from 'react';
import type { FormEvent, ReactNode } from 'react';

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
} from '@/components/ui/alert-dialog';
import { Button } from '@/components/ui/button';
import {
    Dialog,
    DialogContent,
    DialogFooter,
    DialogHeader,
    DialogTitle,
} from '@/components/ui/dialog';
import {
    DropdownMenu,
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuSeparator,
    DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { Input } from '@/components/ui/input';
import { onItsOwn } from '@/lib/artifacts';
import { togglePagePin } from '@/lib/page-pins';
import { reveal } from '@/lib/reveal';
import { orSay } from '@/lib/saves';
import type { OpenedSideChat } from '@/lib/types';

interface Props {
    page: { id: number; title: string; pinned: boolean };
    /** Whether this person may do more than pin it. */
    mayManage: boolean;
    onError: (problem?: string) => void;
    /** What else can be done with it, on top. */
    children?: ReactNode;
}

/** Open what a nano made as an app, pin it, rename it or delete it. */
export default function PageMenu({ page, mayManage, onError, children }: Props) {
    const [open, setOpen] = useState<'rename' | 'delete' | null>(null);
    const { sideChat } = usePage<{ sideChat?: OpenedSideChat | null }>().props;
    // Back to the chat it's listed beside...
    const from = sideChat ? `?side_chat=${sideChat.id}` : '';

    return (
        <>
            <DropdownMenu>
                <DropdownMenuTrigger
                    render={
                        <Button
                            variant="ghost"
                            size="icon"
                            aria-label={`More for ${reveal(page.title)}`}
                            className="text-muted-foreground"
                        />
                    }
                >
                    <EllipsisIcon />
                </DropdownMenuTrigger>
                <DropdownMenuContent align="end" className="w-44">
                    {children && (
                        <>
                            {children}
                            <DropdownMenuSeparator />
                        </>
                    )}
                    <DropdownMenuItem render={<Link href={onItsOwn(page.id)} />}>
                        <AppWindowIcon /> Open as an app
                    </DropdownMenuItem>
                    {mayManage && (
                        <DropdownMenuItem onClick={() => setOpen('rename')}>
                            <PencilIcon /> Rename
                        </DropdownMenuItem>
                    )}
                    <DropdownMenuItem onClick={() => togglePagePin(page, onError)}>
                        {page.pinned ? <PinOffIcon /> : <PinIcon />}
                        {page.pinned ? 'Unpin' : 'Pin'}
                    </DropdownMenuItem>
                    {mayManage && (
                        <DropdownMenuItem variant="destructive" onClick={() => setOpen('delete')}>
                            <Trash2Icon /> Delete
                        </DropdownMenuItem>
                    )}
                </DropdownMenuContent>
            </DropdownMenu>
            <Dialog open={open === 'rename'} onOpenChange={() => setOpen(null)}>
                <DialogContent>
                    <RenameForm page={page} onDone={() => setOpen(null)} />
                </DialogContent>
            </Dialog>
            <AlertDialog open={open === 'delete'} onOpenChange={() => setOpen(null)}>
                <AlertDialogContent>
                    <AlertDialogHeader>
                        <AlertDialogTitle>Delete “{reveal(page.title)}”?</AlertDialogTitle>
                        <AlertDialogDescription>
                            This deletes every version of it, and its link stops working. You can’t
                            undo it.
                        </AlertDialogDescription>
                    </AlertDialogHeader>
                    <AlertDialogFooter>
                        <AlertDialogCancel>Cancel</AlertDialogCancel>
                        <AlertDialogAction
                            variant="destructive"
                            onClick={() => {
                                setOpen(null);
                                router.delete(`/pages/${page.id}${from}`, {
                                    preserveScroll: true,
                                    ...orSay(onError),
                                });
                            }}
                        >
                            Delete it
                        </AlertDialogAction>
                    </AlertDialogFooter>
                </AlertDialogContent>
            </AlertDialog>
        </>
    );
}

function RenameForm({ page, onDone }: { page: Props['page']; onDone: () => void }) {
    const [error, setError] = useState<string>();

    function save(event: FormEvent<HTMLFormElement>) {
        event.preventDefault();
        router.patch(
            `/pages/${page.id}`,
            { title: new FormData(event.currentTarget).get('title') },
            {
                preserveScroll: true,
                preserveState: true,
                ...orSay(setError),
                onError: (errors) => setError(errors.title),
                onSuccess: onDone,
            },
        );
    }

    return (
        <form autoComplete="off" onSubmit={save} className="space-y-4">
            <DialogHeader>
                <DialogTitle>Rename</DialogTitle>
            </DialogHeader>
            <Field label="Title" error={error}>
                {(control) => (
                    <Input
                        {...control}
                        name="title"
                        defaultValue={page.title}
                        maxLength={120}
                        required
                    />
                )}
            </Field>
            <DialogFooter>
                <Button type="button" variant="ghost" onClick={onDone}>
                    Cancel
                </Button>
                <Button type="submit">Save</Button>
            </DialogFooter>
        </form>
    );
}
