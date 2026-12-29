import { CameraIcon, KeyboardIcon } from 'lucide-react';
import { useRef, useState } from 'react';
import type { ComponentProps, ReactNode, SubmitEvent } from 'react';

import Screen from '@/components/computer/Screen';
import { Button } from '@/components/ui/button';
import {
    Dialog,
    DialogContent,
    DialogDescription,
    DialogTitle,
    DialogTrigger,
} from '@/components/ui/dialog';
import { Input } from '@/components/ui/input';
import { Spinner } from '@/components/ui/spinner';
import type { Ending, OpenScreen, ScreenKind } from '@/lib/screen';
import type { Nano } from '@/lib/types';
import { useShared } from '@/lib/use-shared';

interface Props {
    nano: Pick<Nano, 'id' | 'name'> & { is_shared?: boolean };
    screen?: ScreenKind;
    label?: string;
    /** What the nano wants done, if it asked. */
    request?: string;
    variant?: ComponentProps<typeof Button>['variant'];
    /** What ends it, in place of the button that only gives control back. */
    actions?: ReactNode;
    onChange?: (open: boolean) => void;
}

/** A button that opens a nano's browser or desktop over the whole window, for its owner to use. */
export default function TakeControl({
    nano,
    screen = 'browser',
    label = 'Take control',
    request,
    variant,
    actions,
    onChange,
}: Props) {
    const [open, setOpen] = useState(false);

    function change(next: boolean) {
        setOpen(next);
        onChange?.(next);
    }

    return (
        <ControlDialog
            open={open}
            onChange={change}
            trigger={<DialogTrigger render={<Button variant={variant} />}>{label}</DialogTrigger>}
        >
            <Controls
                nano={nano}
                kind={screen}
                request={request}
                actions={actions}
                onClose={() => change(false)}
            />
        </ControlDialog>
    );
}

interface ControlDialogProps {
    open: boolean;
    onChange: (open: boolean) => void;
    trigger?: ReactNode;
    /** Whether nothing in it needs Escape, so that closes it too. */
    closesOnEscape?: boolean;
    /** What gets the focus once it's closed, if that isn't its trigger. */
    finalFocus?: ComponentProps<typeof DialogContent>['finalFocus'];
    children: ReactNode;
}

/** It covers everything. Only its own buttons and Back on a phone close it, and Escape where that's free. */
export function ControlDialog({
    open,
    onChange,
    trigger,
    closesOnEscape = false,
    finalFocus,
    children,
}: ControlDialogProps) {
    return (
        <Dialog
            open={open}
            onOpenChange={(next, { reason }) => {
                // Escape and clicks belong to the page on the screen...
                if (reason === 'trigger-press' || (closesOnEscape && reason === 'escape-key')) {
                    onChange(next);
                }
            }}
        >
            {trigger}
            <DialogContent
                isFull
                showCloseButton={false}
                onBack={() => onChange(false)}
                finalFocus={finalFocus}
                className="inset-0 flex h-(--visible) max-h-none max-w-none translate-x-0 translate-y-0 flex-col gap-0 rounded-none p-0 pt-(--safe-top) transition-none pr-(--safe-right) pb-(--safe-bottom) pl-(--safe-left) sm:max-w-none"
            >
                {children}
            </DialogContent>
        </Dialog>
    );
}

interface ControlsProps extends Pick<Props, 'nano' | 'request' | 'actions'> {
    kind: ScreenKind;
    onClose: () => void;
}

function Controls({ nano, kind, request, actions, onClose }: ControlsProps) {
    const isShared = useShared(nano);
    const [screen, setScreen] = useState<OpenScreen | null>(null);
    const [ending, setEnding] = useState<Ending | null>(null);
    const [typing, setTyping] = useState(false);
    const [tooLong, setTooLong] = useState(false);
    const [exposed, setExposed] = useState(false);
    const status = ending ? 'You don’t have control' : screen ? 'You have control' : 'Connecting…';

    return (
        <>
            <header className="flex flex-wrap items-center gap-2 border-b px-4 py-2">
                <div className="min-w-40 flex-1">
                    <DialogTitle className="text-body font-medium">
                        {nano.name}’s {kind}: <span role="status">{status}</span>
                    </DialogTitle>
                    <DialogDescription className="text-body-sm">
                        {request ??
                            `${nano.name} waits until you’re done. ${kind === 'desktop' ? `Save your work: the rest is lost when someone stops ${nano.name} or the computer turns off.` : `${isShared ? 'It and everyone in this space' : 'It'} can use whatever you sign in to.`}`}
                        <span className="block">
                            {kind === 'desktop'
                                ? 'Programs here can see what you type. Never sign in here.'
                                : 'Never sign in to Nanocrew here.'}
                        </span>
                    </DialogDescription>
                </div>
                {screen && (
                    <>
                        <Button
                            variant="ghost"
                            size="icon"
                            aria-label="Type or paste text"
                            aria-pressed={typing}
                            onClick={() => setTyping(!typing)}
                        >
                            <KeyboardIcon />
                        </Button>
                        <Button
                            variant="ghost"
                            size="icon"
                            aria-label="Save a screenshot"
                            onClick={() => screen.save(`${nano.name}.png`)}
                        >
                            <CameraIcon />
                        </Button>
                    </>
                )}
                {actions ? (
                    <>
                        <Button variant="ghost" onClick={onClose}>
                            Close
                        </Button>
                        {actions}
                    </>
                ) : (
                    <Button onClick={onClose}>{screen ? 'Hand back control' : 'Close'}</Button>
                )}
            </header>
            {screen && <Pasting typing={typing} tooLong={tooLong} onSend={screen.paste} />}
            <div className="relative flex min-h-0 flex-1 items-center justify-center bg-muted">
                {ending ? (
                    <Ended
                        ending={ending}
                        isShared={isShared}
                        onRetry={() => {
                            setExposed(exposed || ending.exposed === true);
                            setEnding(null);
                            setTooLong(false);
                        }}
                    />
                ) : (
                    <Screen
                        label={`${nano.name}’s ${kind}`}
                        nanoId={nano.id}
                        screen={kind}
                        control
                        exposed={exposed}
                        className="absolute inset-0"
                        onOpen={(opened) => {
                            setScreen(opened);
                            opened.focus();
                        }}
                        onPaste={(fits) => setTooLong(!fits)}
                        onEnd={(next) => {
                            setScreen(null);
                            setEnding(next);
                        }}
                    />
                )}
                {!screen && !ending && <Spinner aria-label="Connecting" />}
            </div>
        </>
    );
}

interface EndedProps {
    ending: Ending;
    isShared: boolean;
    onRetry: () => void;
}

/** Why someone doesn’t have control, and the way to it. */
function Ended({ ending, isShared, onRetry }: EndedProps) {
    return (
        <div className="max-w-sm space-y-3 p-4 text-center">
            <div role="alert" className="space-y-3">
                <p>{ending.reason}</p>
                {ending.exposed && isShared && (
                    <p>
                        It runs commands for others in this space too, so they may get to see what
                        you type.
                    </p>
                )}
            </div>
            <Button variant="secondary" onClick={onRetry}>
                {ending.exposed ? 'Take control anyway' : 'Try again'}
            </Button>
        </div>
    );
}

interface PastingProps {
    typing: boolean;
    tooLong: boolean;
    onSend: (text: string) => boolean;
}

function Pasting({ typing, tooLong, onSend }: PastingProps) {
    return (
        <>
            {typing && <TextForm onSend={onSend} />}
            {tooLong && (
                <p role="alert" className="border-b px-4 py-2 text-body-sm text-destructive">
                    That text is too long to paste here. Paste it in smaller parts.
                </p>
            )}
        </>
    );
}

/** Phones have no keyboard for the screen itself, and long text is quicker to paste. */
function TextForm({ onSend }: Pick<PastingProps, 'onSend'>) {
    const field = useRef<HTMLInputElement>(null);

    function send(event: SubmitEvent) {
        event.preventDefault();

        if (field.current && onSend(field.current.value)) {
            field.current.value = '';
        }
    }

    return (
        <form className="flex gap-2 border-b px-4 py-2" onSubmit={send}>
            <Input
                ref={field}
                aria-label="Text to type"
                placeholder="Click a field on the screen, then type or paste here"
                autoComplete="off"
                autoCapitalize="off"
                spellCheck={false}
            />
            <Button type="submit" variant="secondary">
                Send
            </Button>
        </form>
    );
}
