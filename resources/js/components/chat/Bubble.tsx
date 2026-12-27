import { ClockIcon } from 'lucide-react';

import DayHeading from '@/components/chat/DayHeading';
import Files from '@/components/chat/Files';
import Markdown from '@/components/chat/Markdown';
import Message from '@/components/chat/Message';
import QuoteLine from '@/components/chat/QuoteLine';
import { readableIn } from '@/lib/aloud';
import { isByItself } from '@/lib/chat';
import { answersBeingSent, answersIn, namesIn } from '@/lib/replies';
import type { Answer } from '@/lib/replies';
import { reveal } from '@/lib/reveal';
import type { Outgoing } from '@/lib/drafts';
import type { HiddenRuns as Hidden, Nano, Quote, Said, SentFile } from '@/lib/types';

export interface Actions {
    nano: Pick<Nano, 'id' | 'name'>;
    /** Left out where messages can't be answered. */
    onReply?: (
        message: Pick<Said, 'key' | 'by' | 'writer' | 'text' | 'files' | 'forwarded'>,
        /** The words they picked in it, if they did. */
        part: string | undefined,
        nano: Actions['nano'],
    ) => void;
    /** Go to the message with this key. Left out where none answers another. */
    onJump?: (key: string) => void;
    /** Whether someone else, or something, comes right before it. */
    first?: boolean;
    /** The chat's address. Left out where what's said can't be read aloud. */
    place?: string;
}

interface BubbleProps extends Actions {
    entry: Said;
    /** The nano that said it, where there's more than one. */
    author?: string;
}

/** What a message says about how it got here, if it wasn't written in the app. */
const SOURCES: Partial<Record<Said['trigger'], string>> = { mail: 'By email', sms: 'By SMS' };

/** Something that was said, by a person or the nano. */
export function Bubble({ entry, author, ...actions }: BubbleProps) {
    const {
        key,
        by,
        writer,
        text,
        files,
        forwarded,
        trigger,
        routine,
        skill,
        picked,
        at,
        replies,
    } = entry;
    const { onReply } = actions;

    if (by === 'assistant') {
        return (
            <Message
                name={key}
                from="nano"
                isNew
                label={author && `Message from ${author}`}
                text={text}
                heading={routine && <RoutineName name={routine} />}
                // Until it's saved, there's nothing yet to answer...
                onReply={at && onReply ? (part) => onReply(entry, part, actions.nano) : undefined}
                place={readableIn(actions.place, entry)}
            >
                {(text || files.length === 0) && (
                    <Markdown inPassages text={text} streaming={!at} />
                )}
                {files.length > 0 && <Files files={files} />}
            </Message>
        );
    }

    if (routine) {
        return <RoutineStart name={routine} instruction={text} />;
    }

    if (trigger === 'inbox') {
        return <MailFromOthers text={text} />;
    }

    if (isByItself(trigger)) {
        return <SystemNote entry={entry} />;
    }

    return (
        <UserBubble
            {...actions}
            name={key}
            writer={writer}
            text={text}
            picked={picked}
            files={files}
            quotes={replies}
            forwarded={forwarded}
            source={SOURCES[trigger]}
            skill={skill}
        />
    );
}

/** Why a nano goes on though nobody wrote to it. */
function SystemNote({ entry: { text, files } }: { entry: Said }) {
    return (
        <div className="grid w-full justify-items-center gap-2">
            <p className="chat-note wrap-anywhere">{text}</p>
            {files.length > 0 && <Files files={files} />}
        </div>
    );
}

/** Says that a reply is from a routine, and not to something its owner wrote. */
function RoutineName({ name }: { name: string }) {
    return (
        <>
            <ClockIcon aria-hidden="true" className="size-3.5 shrink-0" />
            <span className="min-w-0 wrap-anywhere">{name}</span>
        </>
    );
}

/** The first line says who sent it. */
function MailFromOthers({ text }: { text: string }) {
    const [sender = '', ...rest] = reveal(text).split('\n');

    return <Note summary={`Mail from ${sender}`} text={rest.join('\n')} />;
}

function RoutineStart({ name, instruction }: { name: string; instruction: string }) {
    return <Note summary={`Routine started: ${name}`} text={instruction} />;
}

/** Nobody here typed this, so it doesn't look like a message. */
function Note({ summary, text }: { summary: string; text: string }) {
    return (
        <details className="chat-note">
            <summary className="mx-auto w-fit max-w-full cursor-pointer rounded-md px-1.5 outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring pointer-coarse:py-2.75">
                {summary}
            </summary>
            <p
                dir="auto"
                className="mx-auto w-fit max-w-(--chat-measure) pt-1 text-start wrap-anywhere whitespace-pre-wrap"
            >
                {text}
            </p>
        </details>
    );
}

/** Says that a busy routine did more than the chat shows. */
export function HiddenRuns({ routine, runs }: Hidden) {
    const one = runs === 1;

    return (
        <p className="chat-note">
            {one ? '1 earlier run' : `${runs} earlier runs`} of {routine} {one ? 'isn’t' : 'aren’t'}{' '}
            shown.
        </p>
    );
}

interface UserBubbleProps extends Actions {
    name: string;
    /** Who wrote it, if that's someone else. */
    writer?: string | null;
    text: string;
    /** The option they clicked instead of writing. */
    picked?: string | null;
    files: SentFile[];
    quotes: Quote[];
    forwarded?: boolean;
    /** How it got here, if it wasn't written in the app. */
    source?: string;
    /** Whether the nano hasn't read it yet. */
    queued?: boolean;
    /** The skill that went along with it. */
    skill?: string | null;
}

export function UserBubble({
    nano,
    first,
    name,
    writer,
    text: typed,
    picked,
    files,
    quotes,
    forwarded = false,
    source,
    queued = false,
    skill,
    onReply,
    onJump,
}: UserBubbleProps) {
    const text = picked ? reveal(picked) : typed;
    const answers = answersIn(text, quotes);
    const notes = [skill && `With the skill ${skill}`, queued && 'Not read yet'].filter(Boolean);

    return (
        <Message
            name={name}
            from="owner"
            text={text}
            label={writer ? `Message from ${writer}` : undefined}
            first={first}
            heading={[first && writer, forwarded && 'Forwarded', picked && 'Picked', source]
                .filter(Boolean)
                .join(' · ')}
            note={notes.join(', ')}
            noteLater={queued}
            onReply={
                onReply &&
                ((part) =>
                    onReply({ key: name, by: 'user', writer, text, files, forwarded }, part, nano))
            }
        >
            {files.length > 0 && <Files own files={files} />}
            <Answers answers={answers} nano={nano.name} onJump={onJump} />
        </Message>
    );
}

interface AnswersProps {
    answers: Answer[];
    /** What the nano is called. */
    nano: string;
    onJump?: (key: string) => void;
}

/** What someone wrote, each part under what it answers. */
function Answers({ answers, nano, onJump }: AnswersProps) {
    const names = namesIn(
        answers.map(({ quote }) => quote?.original ?? null),
        nano,
    );

    return (
        answers.some(({ quote, text }) => quote || text) && (
            <div className="bubble">
                {answers.map(({ id, quote, text }, index) => (
                    <div key={id} className="chat-answer">
                        {quote && (
                            <QuoteLine
                                quote={quote}
                                nano={nano}
                                name={names[index]}
                                onJump={onJump}
                            />
                        )}
                        {text && (
                            <p dir="auto" className="whitespace-pre-wrap">
                                {text}
                            </p>
                        )}
                    </div>
                ))}
            </div>
        )
    );
}

interface JustSentProps {
    outgoing: Outgoing;
    /** What the nano is called. A group has several, and what they said has their name. */
    nano?: string;
    day?: string;
}

/** What they just sent, which shows before the server has it, under the day if it's the first of one. */
export function JustSent({ outgoing, nano = '', day }: JustSentProps) {
    const { picks } = outgoing;
    const answers = answersBeingSent(outgoing);

    return (
        <>
            <DayHeading text={day} />
            <Message name={outgoing.key} from="owner" text="" isNew note="Sending" noteLater>
                {picks.length > 0 && (
                    <Files
                        own
                        files={picks.map(({ id, file, preview }) => ({
                            id,
                            name: file.name,
                            size: file.size,
                            image: preview !== undefined,
                            href: preview ?? '',
                        }))}
                    />
                )}
                <Answers answers={answers} nano={nano} />
            </Message>
        </>
    );
}
