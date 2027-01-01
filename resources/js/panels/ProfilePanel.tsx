import { Link, router, usePage } from '@inertiajs/react';
import {
    ArchiveIcon,
    ArchiveRestoreIcon,
    EllipsisIcon,
    FileDownIcon,
    Trash2Icon,
} from 'lucide-react';
import { useCallback, useEffect, useId, useRef, useState } from 'react';
import type { KeyboardEvent } from 'react';

import Field from '@/components/Field';
import LookPicker from '@/components/LookPicker';
import ModeDetails from '@/components/ModeDetails';
import NanoModel from '@/components/models/NanoModel';
import SwitchField from '@/components/SwitchField';
import NanoMail from '@/components/NanoMail';
import NanoVoice from '@/components/NanoVoice';
import NanoUsage from '@/components/usage/NanoUsage';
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
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import {
    Select,
    SelectContent,
    SelectItem,
    SelectTrigger,
    SelectValue,
} from '@/components/ui/select';
import { Switch } from '@/components/ui/switch';
import { Textarea } from '@/components/ui/textarea';
import { MODE_IDS, MODES } from '@/lib/approvals';
import { archive, restore } from '@/lib/archive';
import { afterSave, isChanged, isStale, type } from '@/lib/edit';
import type { Edit } from '@/lib/edit';
import { shrink } from '@/lib/files';
import { reveal } from '@/lib/reveal';
import { inBackground, inTurn } from '@/lib/saves';
import { orToast } from '@/lib/toasts';
import type { ApprovalMode, Look, Nano, Notify, SharedProps } from '@/lib/types';
import { cn } from '@/lib/utils';

const profileUrl = ({ id }: Nano) => `/nanos/${id}`;

function saveChoice(nano: Nano, choice: Partial<Omit<Nano, 'mail'>>) {
    inTurn((done) =>
        router.patch(profileUrl(nano), choice, {
            ...inBackground,
            ...orToast,
            // It may have changed while this waited...
            optimistic: ({ nano: now }) => ({ nano: { ...(now as Nano), ...choice } }),
            onFinish: done,
        }),
    );
}

/** Everything here saves by itself: a choice at once, a text when they leave it. */
export default function ProfilePanel({ nano }: { nano: Nano }) {
    return (
        <div className="relative space-y-6 p-4">
            <MoreActions nano={nano} />
            <div className="flex flex-col items-center pt-2">
                <NanoLook nano={nano} />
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
            <Approvals nano={nano} />
            <Notifications nano={nano} />
            <NanoModel nano={nano} onEffort={(effort) => saveChoice(nano, { effort })} />
            <SwitchField
                label="Can manage other nanos"
                hint="It can make, change, stop and archive nanos in this space, and asks you first as it does for anything else. Approvals and connections stay yours alone."
                checked={nano.manages}
                onChange={(manages) => saveChoice(nano, { manages })}
            />
            <NanoMail nano={nano} />
            <NanoVoice nano={nano} />
            <Introduction nano={nano} />
            <NanoUsage
                nano={nano}
                onLimit={(spending_limit) => saveChoice(nano, { spending_limit })}
            />
            <Instructions nano={nano} />
        </div>
    );
}

/** Shows at once, everywhere the face is. The server's answer comes after. */
function NanoLook({ nano }: { nano: Nano }) {
    const [problem, setProblem] = useState<string>();

    function change(look: Partial<Look>) {
        setProblem(undefined);
        inTurn((done) =>
            router.patch(profileUrl(nano), look, {
                ...inBackground,
                optimistic: ({ crew }) => ({
                    nano: { ...nano, ...look },
                    crew: (crew as SharedProps['crew']).map((member) =>
                        member.id === nano.id ? { ...member, ...look } : member,
                    ),
                }),
                onFinish: done,
            }),
        );
    }

    function upload(picture: File) {
        setProblem(undefined);
        inTurn((done) =>
            router.post(
                `${profileUrl(nano)}/picture`,
                { picture },
                {
                    ...inBackground,
                    onError: (errors) => setProblem(errors.picture),
                    onFinish: done,
                },
            ),
        );
    }

    return (
        <div className="mb-3">
            <LookPicker
                look={nano}
                problem={problem}
                onPick={change}
                onPhoto={(file) => void shrink(file).then(upload)}
            />
        </div>
    );
}

/** Stands for having no choice of its own. */
const ACCOUNT = 'account';

function Approvals({ nano }: { nano: Nano }) {
    const { accountApprovalMode } = usePage<{ accountApprovalMode: ApprovalMode }>().props;
    const mode = nano.approval_mode ?? accountApprovalMode;
    const choices = {
        [ACCOUNT]: `Same as my account (${MODES[accountApprovalMode].label})`,
        ...Object.fromEntries(MODE_IDS.map((id) => [id, MODES[id].label])),
    };

    return (
        <div className="space-y-1.5">
            <Field label="Approvals" hint={MODES[mode].detail}>
                {(control) => (
                    <Select
                        items={choices}
                        value={nano.approval_mode ?? ACCOUNT}
                        onValueChange={(next) =>
                            saveChoice(nano, {
                                approval_mode: next === ACCOUNT ? null : (next as ApprovalMode),
                            })
                        }
                    >
                        <SelectTrigger {...control} className="w-full">
                            <SelectValue />
                        </SelectTrigger>
                        <SelectContent>
                            {Object.entries(choices).map(([id, label]) => (
                                <SelectItem key={id} value={id}>
                                    {label}
                                </SelectItem>
                            ))}
                        </SelectContent>
                    </Select>
                )}
            </Field>
            <ModeDetails mode={mode} />
        </div>
    );
}

const NOTIFY: Record<Notify, string> = {
    everything: 'Everything',
    questions: 'Only when it needs me',
    nothing: 'Nothing',
};

function Notifications({ nano }: { nano: Nano }) {
    return (
        <Field
            label="Notifications"
            hint="Never about a chat you’re looking at. Turn them on in Settings, under General."
        >
            {(control) => (
                <Select
                    items={NOTIFY}
                    value={nano.notify}
                    onValueChange={(next) => next && saveChoice(nano, { notify: next })}
                >
                    <SelectTrigger {...control} className="w-full">
                        <SelectValue />
                    </SelectTrigger>
                    <SelectContent>
                        {Object.entries(NOTIFY).map(([id, label]) => (
                            <SelectItem key={id} value={id}>
                                {label}
                            </SelectItem>
                        ))}
                    </SelectContent>
                </Select>
            )}
        </Field>
    );
}

type TextField = 'name' | 'role' | 'job' | 'introduction';

/**
 * One text of the profile, saved when they leave it or the page.
 *
 * It's sent with what it said when they started, so the server can refuse to overwrite a newer one.
 */
function useProfileText(nano: Nano, field: TextField) {
    const saved = nano[field];
    const [edit, setEdit] = useState<Edit | null>(null);
    const [error, setError] = useState<string>();
    // A save waits its turn, and then sends what's typed by that time...
    const latest = useRef<Edit | null>(null);
    const url = profileUrl(nano);

    const update = useCallback((next: Edit | null) => {
        latest.current = next;
        setEdit(next);
    }, []);

    const save = useCallback(() => {
        if (!latest.current) {
            return;
        }

        inTurn((done) => {
            const typed = latest.current;

            if (!typed || !isChanged(typed)) {
                update(null);
                setError(undefined);
                done();

                return;
            }

            const sent = typed.text;

            update({ ...typed, sent });
            router.patch(
                url,
                { [field]: sent, seen: typed.from },
                {
                    ...inBackground,
                    onSuccess: () => {
                        update(afterSave(latest.current, sent));
                        setError(undefined);
                    },
                    onError: (errors) => setError(latest.current ? errors[field] : undefined),
                    onFinish: done,
                },
            );
        });
    }, [field, update, url]);

    // The browser's Back button takes the field away without leaving it first...
    useEffect(() => save, [save]);

    const stale = isStale(edit, saved);

    return {
        value: edit?.text ?? saved,
        change: (text: string) => update(type(latest.current, saved, text)),
        save: () => {
            if (!stale) {
                save();
            }
        },
        error: stale ? 'This changed while you were editing.' : error,
        /** Drop what they typed and show what's saved. */
        reset: () => {
            update(null);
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
                    'w-full rounded-lg bg-transparent px-2 py-1 text-center outline-none placeholder:text-muted-foreground hover:bg-accent focus:bg-accent pointer-coarse:min-h-10 focus-visible:ring-3 focus-visible:ring-ring/50',
                    className,
                )}
            />
            {error && <Problem id={id} text={error} onReload={reset} />}
        </>
    );
}

/** Other nanos choose whom to ask by this line. */
function Introduction({ nano }: { nano: Nano }) {
    const id = useId();
    const { value, change, save, error, reset } = useProfileText(nano, 'introduction');

    return (
        <div className="space-y-1.5">
            <Label htmlFor={id}>How other nanos see it</Label>
            <Input
                autoComplete="off"
                id={id}
                value={value}
                maxLength={200}
                placeholder={nano.role || 'What to ask it for, in one line'}
                aria-invalid={Boolean(error)}
                aria-describedby={`${id}-note`}
                onChange={(event) => change(event.target.value)}
                onBlur={save}
            />
            {error ? (
                <Problem id={`${id}-note`} text={error} onReload={reset} />
            ) : (
                <p id={`${id}-note`} className="text-body-sm text-muted-foreground">
                    Your other nanos read this to decide what to ask it for.
                </p>
            )}
        </div>
    );
}

function Instructions({ nano }: { nano: Nano }) {
    const id = useId();
    const { value, change, save, error, reset } = useProfileText(nano, 'job');

    return (
        <div className="space-y-1.5">
            <Label htmlFor={id}>Instructions</Label>
            <Textarea
                autoComplete="off"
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
            {nano.written_by_nano && <WrittenByNano nano={nano} by={nano.written_by_nano} />}
        </div>
    );
}

/** Texts that nobody wrote but a nano don't count as anyone's own words until someone says so. */
function WrittenByNano({ nano, by }: { nano: Nano; by: string }) {
    const [problem, setProblem] = useState<string>();

    function vouch() {
        setProblem(undefined);
        inTurn((done) =>
            router.patch(
                profileUrl(nano),
                { looks_right: nano.text_version },
                {
                    ...inBackground,
                    onError: () => setProblem('This changed in the meantime. Read it again first.'),
                    onFinish: done,
                },
            ),
        );
    }

    return (
        <div className="space-y-2 pt-1 text-body-sm text-muted-foreground">
            <p>
                {reveal(by)}, another nano, wrote some of this profile. Until you say it looks
                right, {nano.name} doesn’t take it for your own words.
            </p>
            {problem && (
                <p role="alert" className="text-destructive">
                    {problem}
                </p>
            )}
            <Button variant="secondary" size="sm" onClick={vouch}>
                Looks right
            </Button>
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
    const { mayDelete, mayGiveAway } = usePage<{ mayDelete: boolean; mayGiveAway: boolean }>()
        .props;
    const [deleting, setDeleting] = useState(false);
    const idle = useWhenIdle(nano);
    const { working, refused, setRefused } = idle;

    return (
        <>
            <div className="absolute top-3 right-3">
                <DropdownMenu>
                    <DropdownMenuTrigger
                        render={<Button variant="ghost" size="icon" aria-label="More actions" />}
                    >
                        <EllipsisIcon />
                    </DropdownMenuTrigger>
                    <DropdownMenuContent align="end" className="w-40">
                        {mayGiveAway && (
                            <DropdownMenuItem render={<Link href={`/nanos/${nano.id}/export`} />}>
                                <FileDownIcon />
                                Save as a file
                            </DropdownMenuItem>
                        )}
                        {nano.archived_at ? (
                            <DropdownMenuItem onClick={() => restore(nano)}>
                                <ArchiveRestoreIcon />
                                Restore
                            </DropdownMenuItem>
                        ) : (
                            <DropdownMenuItem
                                disabled={working}
                                onClick={() => {
                                    setRefused(false);
                                    archive(nano, () => setRefused(true));
                                }}
                            >
                                <ArchiveIcon />
                                Archive
                            </DropdownMenuItem>
                        )}
                        {mayDelete && (
                            <DropdownMenuItem
                                disabled={working}
                                variant="destructive"
                                onClick={() => {
                                    setRefused(false);
                                    setDeleting(true);
                                }}
                            >
                                <Trash2Icon />
                                Delete
                            </DropdownMenuItem>
                        )}
                    </DropdownMenuContent>
                </DropdownMenu>
            </div>
            {refused && !deleting && (
                <div className="pr-10">
                    <Busy nano={nano} />
                </div>
            )}
            <DeleteNano nano={nano} idle={idle} open={deleting} onOpenChange={setDeleting} />
        </>
    );
}

/** Archiving and deleting need the nano to be idle, and the server refuses them until it is. */
function useWhenIdle(nano: Nano) {
    const [refused, setRefused] = useState(false);
    const working = usePage<SharedProps>().props.crew.some(
        ({ id, status }) => id === nano.id && status === 'working',
    );

    return {
        working,
        refused,
        setRefused,
        /** Options for a visit that says so here, when it just started working. */
        whenIdle: {
            onStart: () => setRefused(false),
            onHttpException: ({ status }: { status: number }) => {
                setRefused(status === 409);

                return status !== 409;
            },
        },
    };
}

function Busy({ nano }: { nano: Nano }) {
    return (
        <p role="alert" className="text-body-sm text-destructive">
            {nano.name} is working. Stop it here or in its group, or try again when it’s done.
        </p>
    );
}

interface DeleteNanoProps {
    nano: Nano;
    idle: ReturnType<typeof useWhenIdle>;
    open: boolean;
    onOpenChange: (open: boolean) => void;
}

function DeleteNano({
    nano,
    idle: { working, refused, whenIdle },
    open,
    onOpenChange,
}: DeleteNanoProps) {
    const id = useId();
    const [keepMemory, setKeepMemory] = useState(false);
    const { memoryFitsShared, isShared } = usePage<
        SharedProps & { memoryFitsShared: boolean; isShared: boolean }
    >().props;

    return (
        <AlertDialog open={open} onOpenChange={onOpenChange}>
            <AlertDialogContent>
                <AlertDialogHeader>
                    <AlertDialogTitle>Delete {nano.name}?</AlertDialogTitle>
                    <AlertDialogDescription>
                        This deletes its chat, its pages, its computer’s files and its screenshots
                        and videos
                        {isShared && ', for everyone in the space'}. You can’t undo it.
                    </AlertDialogDescription>
                </AlertDialogHeader>
                <div className="space-y-2">
                    <div className="flex items-center justify-between gap-4">
                        <Label htmlFor={id}>Move its memory to shared memory</Label>
                        <Switch id={id} checked={keepMemory} onCheckedChange={setKeepMemory} />
                    </div>
                    {keepMemory && !memoryFitsShared && (
                        <p role="status" className="text-body-sm text-muted-foreground">
                            This is more than shared memory has room for. Nothing new can be saved
                            there until you delete some.
                        </p>
                    )}
                    {(working || refused) && <Busy nano={nano} />}
                </div>
                <AlertDialogFooter>
                    <AlertDialogCancel>Cancel</AlertDialogCancel>
                    <AlertDialogAction
                        variant="destructive"
                        disabled={working}
                        onClick={() =>
                            router.delete(`/nanos/${nano.id}`, {
                                data: { keep_memory: keepMemory },
                                ...whenIdle,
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
