import { router } from '@inertiajs/react';
import { PlusIcon, SquareIcon } from 'lucide-react';
import { useId, useRef } from 'react';
import type { ClipboardEvent, KeyboardEvent, ReactNode, RefObject } from 'react';

import { DictationLine, DictationStatus, MicButton } from '@/components/chat/Dictation';
import { KeepAtItLine } from '@/components/chat/KeepAtIt';
import MentionList from '@/components/chat/MentionList';
import Picks from '@/components/chat/Picks';
import ReplyChip from '@/components/chat/ReplyChip';
import SendButtons from '@/components/chat/SendButtons';
import SkillPicker, { SlashButton, useSkillPicker } from '@/components/chat/SkillPicker';
import Problem from '@/components/Problem';
import { Button } from '@/components/ui/button';
import { NOT_HERE } from '@/lib/commands';
import type { Command } from '@/lib/commands';
import { useMention } from '@/lib/mention-box';
import type { Choice } from '@/lib/mentions';
import { MAX_TEXT, MESSAGE_BOX } from '@/lib/message';
import type { MessageForm } from '@/lib/message';
import { useSpeaking } from '@/lib/speaking';
import { cn } from '@/lib/utils';

interface Props {
    name: string;
    /** The chat's address, such as `/nanos/1`. */
    chat: string;
    placeholder?: string;
    working: boolean;
    /** Whether a message can wait until something is done. */
    canQueue: boolean;
    /** Buttons beside the one for files. */
    tools?: ReactNode;
    /** What a nano's main chat can do when it's picked with `/`, besides what every chat can. */
    commands?: Command[];
    /** The nanos in a group, which a message can be for. A chat with one has none. */
    nanos?: NonNullable<Choice['nano']>[];
    /** The other nanos, which a message to one can mention. */
    others?: NonNullable<Choice['nano']>[];
    /** Shown above the box, unless there's a list there. */
    note?: ReactNode;
    /** Starts a voice chat, where there can be one. */
    onTalk?: () => void;
    message: MessageForm;
    /** Where the text goes, for whatever else wants to put the focus there. */
    box: RefObject<HTMLTextAreaElement | null>;
}

/** Where a message is written, with its files and what's going on with the last one. */
export default function Composer({
    name,
    chat,
    placeholder,
    working,
    canQueue,
    tools,
    commands = NOT_HERE,
    nanos,
    others = [],
    note,
    onTalk,
    message: written,
    box,
}: Props) {
    const { message, ...speaking } = useSpeaking(chat, name, written, box);
    const { text, picks, answers, sending, problem, write, add, remove, reply } = message;
    const label = `Message ${name}`;
    const mention = useMention(message, nanos ?? others, box, nanos !== undefined);
    const skills = useSkillPicker(message, [...commands, ...everywhere(name, chat)], nanos);
    const chipId = useId();

    function send(options?: { queued: boolean }) {
        // What they're saying may still belong to it...
        if (!speaking.isListening && !skills.runWritten()) {
            message.send(options);
        }
    }

    return (
        <form
            autoComplete="off"
            className="chat-column pb-3 md:pb-4"
            onSubmit={(event) => {
                event.preventDefault();
                send();

                if (canQueue) {
                    box.current?.focus();
                }
            }}
        >
            <Problem text={problem} className="mb-2" />
            <DictationStatus {...speaking} />
            <p role="status" className="sr-only">
                {sending && `Sending ${sending}`}
            </p>
            {mention.isOpen ? (
                <MentionList {...mention.list} />
            ) : skills.isOpen ? (
                <SkillPicker {...skills.list} />
            ) : (
                note
            )}
            <div className="chat-box">
                {answers && (
                    <ReplyChip
                        id={chipId}
                        reply={answers}
                        nano={name}
                        onCancel={() => {
                            reply(undefined);
                            box.current?.focus();
                        }}
                    />
                )}
                <KeepAtItLine isOn={message.keepsAt} />
                <DictationLine {...speaking} />
                {picks.length > 0 && <Picks picks={picks} onRemove={remove} />}
                <div
                    className={cn(
                        'flex items-end gap-1 pointer-fine:[&_button]:h-9 pointer-fine:[&_button]:min-w-9 [&_button]:rounded-full',
                        canQueue && 'max-sm:flex-wrap',
                    )}
                >
                    {!nanos && <FileButton onFiles={add} />}
                    {tools}
                    <textarea
                        {...skills.control}
                        {...mention.control}
                        id={MESSAGE_BOX}
                        ref={box}
                        rows={1}
                        aria-describedby={answers && chipId}
                        aria-label={label}
                        placeholder={placeholder ?? label}
                        maxLength={MAX_TEXT}
                        value={text}
                        onChange={({ target }) => write(target.value, target.selectionStart)}
                        onSelect={mention.onSelect}
                        onBlur={mention.close}
                        onKeyDown={(event) => {
                            if (mention.onKeyDown(event) || skills.onKey(event)) {
                                return;
                            }

                            if (isSend(event)) {
                                event.preventDefault();
                                send({ queued: canQueue && (event.ctrlKey || event.metaKey) });
                            } else if (answers && !speaking.isListening && isCancel(event)) {
                                event.preventDefault();
                                reply(undefined);
                            }
                        }}
                        onPaste={(event) => {
                            const files = nanos ? [] : filesIn(event);

                            if (files.length > 0) {
                                event.preventDefault();
                                add(files);
                            }
                        }}
                        className={cn(
                            'field-sizing-content max-h-52 min-h-9 min-w-0 flex-1 resize-none bg-transparent px-1.5 py-2 text-base/5 outline-none placeholder:text-muted-foreground md:text-body-lg/5 pointer-coarse:min-h-10 pointer-coarse:py-2.5',
                            // Three buttons leave no room beside it on a phone...
                            canQueue && 'max-sm:order-first max-sm:basis-full max-sm:px-1.5',
                        )}
                    />
                    <div className="ml-auto flex gap-1">
                        <SlashButton
                            message={message}
                            isOpen={skills.isOpen}
                            onPress={() => box.current?.focus()}
                        />
                        <MicButton {...speaking} />
                        {working && (
                            // On a phone it makes room for the words beside it...
                            <div className={cn(canQueue && !message.isEmpty && 'max-sm:hidden')}>
                                <StopButton name={name} chat={chat} />
                            </div>
                        )}
                        <SendButtons
                            message={{ ...message, send }}
                            working={working}
                            canQueue={canQueue}
                            onSend={() => box.current?.focus()}
                            onTalk={onTalk}
                        />
                    </div>
                </div>
            </div>
        </form>
    );
}

function FileButton({ onFiles }: { onFiles: (files: File[]) => void }) {
    const input = useRef<HTMLInputElement>(null);

    return (
        <>
            <Button
                variant="ghost"
                size="icon"
                aria-label="Add files"
                className="text-muted-foreground"
                onClick={() => input.current?.click()}
            >
                <PlusIcon />
            </Button>
            <input
                ref={input}
                hidden
                multiple
                type="file"
                aria-label="Files"
                onChange={({ target }) => {
                    onFiles(Array.from(target.files ?? []));
                    // Forget them here, so the same file can be chosen twice in a row...
                    target.value = '';
                }}
            />
        </>
    );
}

/** The commands of every chat. Stop is last, so nobody picks it by pressing Enter too soon. */
function everywhere(name: string, chat: string): Command[] {
    return [
        {
            name: 'skills',
            description: 'See, add and change your skills',
            run: () => router.visit('/settings/skills'),
        },
        {
            name: 'stop',
            description: `Stop what ${name} is doing for you here`,
            run: () => stop(chat),
        },
    ];
}

function stop(chat: string) {
    // Async, or it would cancel a message that's on its way...
    const options = { async: true, preserveScroll: true, preserveState: true };

    router.post(`${chat}/stop`, {}, options);
}

function StopButton({ name, chat }: { name: string; chat: string }) {
    return (
        <Button
            variant="secondary"
            size="icon"
            aria-label={`Stop ${name}`}
            onClick={() => stop(chat)}
        >
            <SquareIcon className="size-3 fill-current" />
        </Button>
    );
}

/** Enter sends, unless it starts a new line or picks a word in an input method. */
function isSend({ key, shiftKey, nativeEvent }: KeyboardEvent): boolean {
    return key === 'Enter' && !shiftKey && !nativeEvent.isComposing;
}

/** Escape also closes the list of an input method. */
function isCancel({ key, nativeEvent }: KeyboardEvent): boolean {
    return key === 'Escape' && !nativeEvent.isComposing;
}

/** The files in what's pasted. Text copied from a document can bring a picture of itself along. */
function filesIn({ clipboardData }: ClipboardEvent): File[] {
    return clipboardData.types.includes('text/plain') ? [] : Array.from(clipboardData.files);
}
