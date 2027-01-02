import { router, useForm, usePage } from '@inertiajs/react';
import { EllipsisVerticalIcon, PencilIcon, SquarePenIcon, Trash2Icon } from 'lucide-react';
import { useState } from 'react';
import type { FormEvent } from 'react';

import Field from '@/components/Field';
import Problem from '@/components/Problem';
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
import { ifOffline } from '@/lib/saves';
import { titleOf } from '@/lib/side-chats';
import type { Nano, OpenedSideChat, SharedProps } from '@/lib/types';

const item = 'md:pointer-coarse:min-h-11';

export type Asked = 'rename' | 'delete';

interface Props {
    nano: Nano;
    sideChat: OpenedSideChat | null;
    onAsk: (asked: Asked) => void;
}

// A narrow bar has them in its menu, because the name of the chat needs the room...
const button = 'text-muted-foreground @max-md/header:hidden pointer-coarse:size-11';

const hasNewChat = (nano: Nano, moreChats?: boolean) => Boolean(moreChats) && !nano.archived_at;
const newChat = (nano: Nano) => router.post(`/nanos/${nano.id}/chats`);

/** What someone can do with a chat itself: begin another one with the same nano, and name or delete this one. */
export default function ChatActions({ nano, sideChat, onAsk }: Props) {
    const { moreChats } = usePage<SharedProps>().props;

    return (
        <>
            {hasNewChat(nano, moreChats) && (
                <Button
                    variant="ghost"
                    size="icon"
                    aria-label={`New chat with ${nano.name}`}
                    title="New chat"
                    className={button}
                    onClick={() => newChat(nano)}
                >
                    <SquarePenIcon />
                </Button>
            )}
            {sideChat && (
                <DropdownMenu>
                    <DropdownMenuTrigger
                        render={
                            <Button
                                variant="ghost"
                                size="icon"
                                aria-label="Options for this chat"
                                className={button}
                            />
                        }
                    >
                        <EllipsisVerticalIcon />
                    </DropdownMenuTrigger>
                    <DropdownMenuContent align="end" className="w-40">
                        <ChangeItems sideChat={sideChat} onAsk={onAsk} />
                    </DropdownMenuContent>
                </DropdownMenu>
            )}
        </>
    );
}

/** The same, for the menu of a narrow bar. */
export function ChatActionItems({ nano, sideChat, onAsk }: Props) {
    const { moreChats } = usePage<SharedProps>().props;
    const isNewOffered = hasNewChat(nano, moreChats);

    if (!isNewOffered && !sideChat) {
        return null;
    }

    return (
        <>
            {isNewOffered && (
                <DropdownMenuItem className={item} onClick={() => newChat(nano)}>
                    <SquarePenIcon /> New chat
                </DropdownMenuItem>
            )}
            {sideChat && <ChangeItems sideChat={sideChat} onAsk={onAsk} />}
            <DropdownMenuSeparator />
        </>
    );
}

function ChangeItems({ sideChat, onAsk }: { sideChat: OpenedSideChat; onAsk: Props['onAsk'] }) {
    return (
        <>
            <DropdownMenuItem className={item} onClick={() => onAsk('rename')}>
                <PencilIcon /> Rename
            </DropdownMenuItem>
            {sideChat.may_delete && (
                <DropdownMenuItem
                    variant="destructive"
                    className={item}
                    onClick={() => onAsk('delete')}
                >
                    <Trash2Icon /> Delete
                </DropdownMenuItem>
            )}
        </>
    );
}

interface DialogsProps {
    nano: Nano;
    sideChat: OpenedSideChat;
    asked?: Asked;
    onClose: () => void;
}

/** What the two ask before they do anything. */
export function ChatDialogs({ nano, sideChat, asked, onClose }: DialogsProps) {
    return (
        <>
            <Rename sideChat={sideChat} isOpen={asked === 'rename'} onClose={onClose} />
            <Removal
                name={nano.name}
                sideChat={sideChat}
                isOpen={asked === 'delete'}
                onClose={onClose}
            />
        </>
    );
}

interface DialogProps {
    sideChat: OpenedSideChat;
    isOpen: boolean;
    onClose: () => void;
}

function Rename({ sideChat, isOpen, onClose }: DialogProps) {
    return (
        <Dialog open={isOpen} onOpenChange={onClose}>
            <DialogContent>
                <RenameForm sideChat={sideChat} onClose={onClose} />
            </DialogContent>
        </Dialog>
    );
}

/** On its own, so it begins with the name the chat has when it opens. */
function RenameForm({ sideChat, onClose }: Omit<DialogProps, 'isOpen'>) {
    const form = useForm({ title: sideChat.title });

    function submit(event: FormEvent) {
        event.preventDefault();
        form.patch(`/chats/${sideChat.id}`, {
            preserveScroll: true,
            preserveState: true,
            ...ifOffline((reason) => form.setError('title', reason)),
            onSuccess: onClose,
        });
    }

    return (
        <form autoComplete="off" onSubmit={submit} className="space-y-4">
            <DialogHeader>
                <DialogTitle>Rename this chat</DialogTitle>
            </DialogHeader>
            <Field label="Name" error={form.errors.title}>
                {(control) => (
                    <Input
                        {...control}
                        required
                        maxLength={80}
                        value={form.data.title}
                        onChange={(event) => form.setData('title', event.target.value)}
                    />
                )}
            </Field>
            <DialogFooter>
                <Button type="button" variant="ghost" onClick={onClose}>
                    Cancel
                </Button>
                <Button type="submit" disabled={form.processing}>
                    Save
                </Button>
            </DialogFooter>
        </form>
    );
}

function Removal({ name, sideChat, isOpen, onClose }: DialogProps & { name: string }) {
    const { isShared } = usePage<{ isShared?: boolean }>().props;
    const [problem, setProblem] = useState<string>();

    function change() {
        setProblem(undefined);
        onClose();
    }

    function remove() {
        setProblem(undefined);
        router.delete(`/chats/${sideChat.id}`, {
            ...ifOffline(setProblem),
            onHttpException: ({ status }) => {
                if (status !== 409) {
                    return true;
                }

                setProblem('Something is still going on in this chat. Stop it first.');

                return false;
            },
        });
    }

    return (
        <AlertDialog open={isOpen} onOpenChange={change}>
            <AlertDialogContent>
                <AlertDialogHeader>
                    <AlertDialogTitle>Delete “{titleOf(sideChat)}”?</AlertDialogTitle>
                    <AlertDialogDescription>
                        Everything said in this chat is lost
                        {isShared && ', for everyone in the space'}. {name} keeps what it remembers,
                        its files and its other chats.
                    </AlertDialogDescription>
                </AlertDialogHeader>
                <Problem text={problem} />
                <AlertDialogFooter>
                    <AlertDialogCancel>Cancel</AlertDialogCancel>
                    <AlertDialogAction variant="destructive" onClick={remove}>
                        Delete chat
                    </AlertDialogAction>
                </AlertDialogFooter>
            </AlertDialogContent>
        </AlertDialog>
    );
}
