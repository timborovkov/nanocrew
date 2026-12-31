import { useId, useState } from 'react';
import type { SubmitEvent } from 'react';

import type { Props } from '@/components/chat/ApprovalCard';
import ChatCard from '@/components/chat/ChatCard';
import InquiryInput from '@/components/chat/InquiryInput';
import Markdown from '@/components/chat/Markdown';
import Problem from '@/components/Problem';
import { Button } from '@/components/ui/button';
import { alsoHeld, reasons } from '@/lib/approvals';
import { filledFrom, isTyped, oneClick, slotsIn, slotsOf } from '@/lib/inquiries';
import type { Values } from '@/lib/inquiries';
import { cardId } from '@/lib/jump';
import { reveal } from '@/lib/reveal';
import { serviceCall } from '@/lib/tools';
import { useAnswer } from '@/lib/use-answer';
import { useYes } from '@/lib/use-yes';

/** What a connected server wants to know before it goes on. Its words are a stranger's, and say whose they are. */
export default function InquiryCard({ nano, card, held, services, note }: Props) {
    const { message_id: messageId, questions: asked } = card;
    const [values, setValues] = useState<Values>({});
    const { answer, sending: skipping } = useAnswer(nano.id, messageId, asked);
    const { say, sending, problem } = useYes(nano.id, messageId);
    const formId = useId();
    const busy = skipping || sending;
    const nameOf = (tool: string) => serviceCall(tool, services)?.name ?? 'The service';
    const asking = asked.filter(({ inquiry }) => inquiry);
    const names = [...new Set(asking.map(({ tool }) => nameOf(tool)))].join(' and ');
    const slots = slotsIn(asked);
    const single = oneClick(slots);
    const isGone = asked.some(({ outdated }) => outdated);

    function send(event: Parameters<typeof say>[1], given: Values) {
        say(
            {
                message_id: messageId,
                calls: asked.map(({ id }) => id),
                approve: true,
                filled: filledFrom(slots, given).map((one) => ({ ...one })),
            },
            event,
        );
    }

    function submit(event: SubmitEvent) {
        event.preventDefault();

        if (!busy) {
            send(event, values);
        }
    }

    return (
        <ChatCard
            id={cardId(messageId)}
            label="Needs your OK"
            title={`${names} asks you first`}
            actions={
                <>
                    {single && !isGone && (
                        <ul aria-label="Answers" className="grid w-full gap-1.5">
                            {single.options.map(({ value, label }) => (
                                <li key={value}>
                                    <Button
                                        variant="outline"
                                        disabled={busy}
                                        className="h-auto w-full justify-start px-3 py-2 text-start whitespace-normal"
                                        onClick={(event) =>
                                            send(event, { [single.slot.id]: [value] })
                                        }
                                    >
                                        <span dir="auto" className="min-w-0 wrap-anywhere">
                                            {reveal(label)}
                                        </span>
                                    </Button>
                                </li>
                            ))}
                        </ul>
                    )}
                    {!single && !isGone && (
                        <Button type="submit" form={formId} disabled={busy}>
                            Send answer
                        </Button>
                    )}
                    <Button
                        variant={isGone ? 'secondary' : 'ghost'}
                        disabled={busy}
                        onClick={(event) => answer(event, false)}
                    >
                        {isGone ? 'Continue without it' : 'Don’t answer'}
                    </Button>
                    {single && <Problem text={problem} className="w-full" />}
                </>
            }
        >
            {note && <p>{note}</p>}
            {reasons(asked).map((reason) => (
                <p key={reason}>{reason}</p>
            ))}
            <form
                id={formId}
                onSubmit={submit}
                className="mt-2 space-y-4 text-body text-foreground"
            >
                {asking.map(({ id, tool, inquiry }) =>
                    inquiry?.map((form) => (
                        <div key={`${id}-${form.key}`} className="space-y-3">
                            <div className="space-y-1">
                                {names !== nameOf(tool) && (
                                    <p className="text-body-sm font-medium">{nameOf(tool)}</p>
                                )}
                                <div className="chat-quote">
                                    <Markdown text={reveal(form.message)} />
                                </div>
                            </div>
                            {single ? (
                                <p dir="auto" className="font-medium wrap-anywhere">
                                    {reveal(single.slot.field.label)}
                                    {single.slot.field.hint && (
                                        <span className="block text-body-sm font-normal text-muted-foreground">
                                            {reveal(single.slot.field.hint)}
                                        </span>
                                    )}
                                </p>
                            ) : (
                                slotsOf(id, form).map((slot) => (
                                    <InquiryInput
                                        key={slot.id}
                                        field={slot.field}
                                        values={values[slot.id] ?? []}
                                        onChange={(given) =>
                                            setValues((before) => ({ ...before, [slot.id]: given }))
                                        }
                                    />
                                ))
                            )}
                        </div>
                    )),
                )}
                {!single && <Problem text={problem} />}
            </form>
            {slots.some(isTyped) && (
                <p className="mt-3">
                    {names} gets what you write here. Never enter a password or a key.
                </p>
            )}
            {asked.length > asking.length && (
                <p>Your answer also allows the other actions above.</p>
            )}
            {isGone && (
                <p className="text-warning">
                    This tool changed or went away since {nano.name} asked, so it won’t be used.
                </p>
            )}
            {held > 0 && <p>{alsoHeld(held)}</p>}
        </ChatCard>
    );
}
