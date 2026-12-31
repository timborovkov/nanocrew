import { Link } from '@inertiajs/react';
import { Fragment } from 'react';
import type { MouseEvent } from 'react';

import ChatCard from '@/components/chat/ChatCard';
import EditCall from '@/components/chat/EditCall';
import AgentLogo from '@/components/coding/AgentLogo';
import TakeControl from '@/components/computer/TakeControl';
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
import { alsoHeld, covered, offered, question, reasons } from '@/lib/approvals';
import { startsFrom } from '@/lib/coding';
import { mayEdit, yesTo } from '@/lib/edits';
import { cardId } from '@/lib/jump';
import { loginName } from '@/lib/keychain';
import { reveal } from '@/lib/reveal';
import { isLoginRequest, isTakeover } from '@/lib/screen';
import { serviceCall, toolNames } from '@/lib/tools';
import type { Card, Nano, Question, Service } from '@/lib/types';
import { useAnswer } from '@/lib/use-answer';
import { useEdits } from '@/lib/use-edits';
import type { Edits } from '@/lib/use-edits';

export interface Props {
    nano: Pick<Nano, 'id' | 'name'> & { is_shared?: boolean };
    card: Card;
    /** How many other calls in the same step wait for the answer. */
    held: number;
    services: Service[];
    /** Who the nano needs this for, if it isn't for itself. */
    note: string | null;
}

export default function ApprovalCard({ nano, card, held, services, note }: Props) {
    const { message_id: messageId, questions: asked, offer } = card;
    const uses = usesIn(asked, services);
    const lost = usesIn(
        asked.filter(({ outdated }) => outdated),
        services,
    );
    const nothingLeft = asked.every(({ outdated }) => outdated);
    const unseen = nothingLeft ? [] : uses.filter(({ review }) => review);
    const covers = covered(asked);
    const { answer, sending } = useAnswer(nano.id, messageId, asked);
    const edits = useEdits(nano.id, messageId, asked);

    return (
        <ChatCard
            id={cardId(messageId)}
            label="Needs your OK"
            title={question(asked, services)}
            actions={
                <Answers
                    asked={asked}
                    nothingLeft={nothingLeft}
                    offer={offer && offered(offer, services)}
                    covers={covers.length > 0}
                    sending={sending}
                    answer={answer}
                    edits={edits}
                />
            }
        >
            <About asked={asked} />
            {note && <p>{note}</p>}
            {reasons(asked).map((reason) => (
                <p key={reason}>{reason}</p>
            ))}
            {covers.map((text) => (
                <p key={text}>{text}</p>
            ))}
            {lost.length > 0 && (
                <p>
                    {toolNames(lost, uses)} changed or went away since {nano.name} asked, so it
                    won’t be used. {nothingLeft && `${nano.name} can ask again.`}
                </p>
            )}
            <Gone asked={asked} name={nano.name} />
            {unseen.length > 0 && <Unseen unseen={unseen} uses={uses} />}
            <LoginNeeded asked={asked} nano={nano} />
            {asked.some(isTakeover) && <Takeover nano={nano} />}
            {held > 0 && <p>{alsoHeld(held)}</p>}
            {offer && asked.some(({ lent }) => lent) && (
                <p>Always allow also counts when other nanos ask through {nano.name}.</p>
            )}
            {edits.texts && !nothingLeft && <EditCall edits={edits} texts={edits.texts} />}
        </ChatCard>
    );
}

interface AnswersProps extends Pick<ReturnType<typeof useAnswer>, 'answer' | 'sending'> {
    asked: Question[];
    nothingLeft: boolean;
    offer: ReturnType<typeof offered> | null;
    /** Whether a yes can go for the rest of the request. */
    covers: boolean;
    edits: Edits;
}

function Answers({ asked, nothingLeft, offer, covers, sending, answer, edits }: AnswersProps) {
    if (nothingLeft) {
        return (
            <Button disabled={sending} onClick={(event) => answer(event, false)}>
                Continue without {asked.length === 1 ? 'it' : 'them'}
            </Button>
        );
    }

    if (edits.texts) {
        return (
            <>
                <Button type="submit" form={edits.formId} disabled={edits.sending}>
                    {yesTo(asked)}
                </Button>
                <Button variant="secondary" disabled={edits.sending} onClick={edits.cancel}>
                    Cancel
                </Button>
            </>
        );
    }

    return (
        <>
            <Button disabled={sending} onClick={(event) => answer(event, true)}>
                Allow once
            </Button>
            {mayEdit(asked) && (
                <Button
                    id={edits.buttonId}
                    variant="secondary"
                    disabled={sending}
                    onClick={edits.begin}
                >
                    Edit
                </Button>
            )}
            {covers && (
                <Button
                    variant="secondary"
                    disabled={sending}
                    onClick={(event) => answer(event, true, 'request')}
                >
                    Allow for this request
                </Button>
            )}
            {offer && (
                <AlwaysAllow
                    {...offer}
                    disabled={sending}
                    onConfirm={(event) => answer(event, true, 'always')}
                />
            )}
            <Button
                variant="secondary"
                disabled={sending}
                onClick={(event) => answer(event, false)}
            >
                Deny
            </Button>
        </>
    );
}

/** What the calls are about, where their inputs don't say it. */
function About({ asked }: { asked: Question[] }) {
    return asked.map(({ id, request, login, workplace, computer }) => (
        <Fragment key={id}>
            {request && <p className="font-mono text-label break-all text-foreground">{request}</p>}
            {login && <p className="wrap-anywhere text-foreground">{loginName(login)}</p>}
            {workplace && (
                <p className="flex items-center gap-2 text-foreground">
                    <AgentLogo agent={workplace.agent} className="size-6" />
                    <span className="min-w-0 wrap-anywhere">{reveal(startsFrom(workplace))}</span>
                </p>
            )}
            {computer && (
                <p className="wrap-anywhere text-foreground">
                    {reveal(`${computer.name}, ${computer.system}, as ${computer.runs_as}`)}
                </p>
            )}
        </Fragment>
    ));
}

/** Says why something can't go ahead, for what isn't a connected tool. */
function Gone({ asked, name }: { asked: Question[]; name: string }) {
    const gone = new Set(asked.filter(({ outdated }) => outdated).map(({ tool }) => tool));

    return (
        <>
            {gone.has('sign_in') && <p>This login is gone, or {name} may not use it any more.</p>}
            {(gone.has('start_coding') || gone.has('continue_coding')) && (
                <p>This code workplace changed since {name} asked, or is gone.</p>
            )}
            {gone.has('run_on_computer') && (
                <p>
                    This computer was changed or disconnected since {name} asked, or {name} may not
                    use it any more.
                </p>
            )}
        </>
    );
}

/** The form for a login is only on a card of its own, so here it has to be in the keychain first. */
function LoginNeeded({ asked, nano }: { asked: Question[] } & Pick<Props, 'nano'>) {
    return asked.some(isLoginRequest) ? (
        <p>
            It also wants a login. Add it in{' '}
            <Link href="/settings/keychain" className="text-link hover:underline">
                your keychain
            </Link>{' '}
            before you allow this, and let {nano.name} use it.
        </p>
    ) : null;
}

/** Saying yes to this together with something else also tells the nano that its owner is done. */
function Takeover({ nano }: Pick<Props, 'nano'>) {
    return (
        <div className="flex flex-wrap items-center gap-2">
            <p className="min-w-40 flex-1">
                It also needs you in its browser. Do your part there before you allow this.
            </p>
            <TakeControl nano={nano} variant="secondary" />
        </div>
    );
}

type Use = ReturnType<typeof serviceCall> & object;

function usesIn(asked: Question[], services: Service[]): Use[] {
    return asked.flatMap(({ tool }) => serviceCall(tool, services) ?? []);
}

function Unseen({ unseen, uses }: { unseen: Use[]; uses: Use[] }) {
    return (
        <p>
            {unseenText(unseen, uses)}
            {[...new Map(unseen.map(({ id, name }) => [id, name]))].map(([id, name]) => (
                <Link
                    key={id}
                    href={`/settings/connections/${id}`}
                    className="ml-1 text-link hover:underline"
                >
                    Look at {name}
                </Link>
            ))}
        </p>
    );
}

function unseenText(unseen: Use[], uses: Use[]): string {
    const [only] = unseen;

    if (new Set(unseen.map(({ call }) => call)).size > 1 || !only) {
        return `${toolNames(unseen, uses)} are new or changed since you last looked.`;
    }

    return only.review === 'new'
        ? `You haven’t looked at ${toolNames(unseen, uses)} yet.`
        : `${toolNames(unseen, uses)} changed since you last looked at it.`;
}

interface AlwaysAllowProps {
    name: string;
    scope: string;
    disabled: boolean;
    onConfirm: (event: MouseEvent) => void;
}

/** Asks again, because this covers far more than what's on the card. */
function AlwaysAllow({ name, scope, disabled, onConfirm }: AlwaysAllowProps) {
    return (
        <AlertDialog>
            <AlertDialogTrigger render={<Button variant="secondary" disabled={disabled} />}>
                Always allow
            </AlertDialogTrigger>
            <AlertDialogContent>
                <AlertDialogHeader>
                    <AlertDialogTitle>Always allow: {name}</AlertDialogTitle>
                    <AlertDialogDescription>{scope}</AlertDialogDescription>
                </AlertDialogHeader>
                <AlertDialogFooter>
                    <AlertDialogCancel>Cancel</AlertDialogCancel>
                    <AlertDialogAction onClick={onConfirm}>Always allow</AlertDialogAction>
                </AlertDialogFooter>
            </AlertDialogContent>
        </AlertDialog>
    );
}
