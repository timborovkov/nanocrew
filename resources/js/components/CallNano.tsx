import { router, useHttp, usePage } from '@inertiajs/react';
import { useState } from 'react';

import Setting from '@/components/settings/Setting';
import CopyButton from '@/components/chat/CopyButton';
import ConfirmButton from '@/components/ConfirmButton';
import Field from '@/components/Field';
import NanoSelect from '@/components/messaging/NanoSelect';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { ifOffline, inBackground, inTurn } from '@/lib/saves';
import type { SharedProps } from '@/lib/types';

const URL = '/settings/calls/phone';

/** The phone that someone calls their nano from. */
export interface Phone {
    number: string;
    nano_id: number | null;
    /** Too many wrong codes were typed in. */
    is_locked: boolean;
}

/** Lets someone call their nano, on the number of whoever installed Nanocrew. */
export default function CallNano({
    number,
    company,
    phone,
}: {
    number: string;
    /** The phone company that carries it. */
    company: string | null;
    phone: Phone | null;
}) {
    const [code, setCode] = useState<string>();
    const [isChanging, setIsChanging] = useState(false);

    return (
        <Setting
            id="call-nano"
            title="Call your nano"
            about={
                <>
                    Call <PhoneLink number={number} /> from your phone, type in your code, and talk.
                    What you ask for lands in the chat, and the answer is spoken.
                </>
            }
            className="space-y-4"
        >
            {code && phone && <Code code={code} />}
            {phone && !isChanging ? (
                <LinkedPhone phone={phone} onChange={() => setIsChanging(true)} />
            ) : (
                <LinkPhone
                    phone={phone}
                    onLinked={(made) => {
                        setCode(made);
                        setIsChanging(false);
                        router.reload({ only: ['phone'] });
                    }}
                />
            )}
            <p className="text-body-sm text-muted-foreground">
                The sound of both of you goes through {company ?? 'a phone company'}, OpenRouter and
                the company that runs the voice. You pay OpenRouter by the minute. Whatever your
                nano does because of a call is always checked, because phone lines aren’t safe.
            </p>
        </Setting>
    );
}

function PhoneLink({ number }: { number: string }) {
    return (
        <a href={`tel:${number}`} className="whitespace-nowrap text-link hover:underline">
            {number}
        </a>
    );
}

function Code({ code }: { code: string }) {
    return (
        <div role="status" className="space-y-2 rounded-xl border px-4 py-3 text-body">
            <p>Your code. You see it only now, so save it with the number in your contacts.</p>
            <div className="flex items-center gap-1">
                <code className="rounded-md bg-muted px-2 py-1.5 font-mono text-body">{code}</code>
                <CopyButton label="Copy code" read={() => code} />
            </div>
        </div>
    );
}

function LinkedPhone({ phone, onChange }: { phone: Phone; onChange: () => void }) {
    const { crew } = usePage<SharedProps>().props;
    const [error, setError] = useState<string>();

    function pick(nano_id: number) {
        setError(undefined);
        inTurn((done) =>
            router.patch(
                URL,
                { nano_id },
                {
                    ...inBackground,
                    ...ifOffline(setError),
                    optimistic: () => ({ phone: { ...phone, nano_id } }),
                    onError: (errors) => setError(errors.nano_id),
                    onFinish: done,
                },
            ),
        );
    }

    return (
        <div className="space-y-4">
            <p className="text-body">
                You call from <span className="font-medium whitespace-nowrap">{phone.number}</span>.
            </p>
            {phone.is_locked && (
                <p role="alert" className="text-body-sm text-destructive">
                    Someone typed in too many wrong codes, so nobody can call with this one. Get a
                    new code.
                </p>
            )}
            <NanoSelect crew={crew} nanoId={phone.nano_id} error={error} onPick={pick} />
            <div className="flex flex-wrap gap-3">
                <Button size="sm" variant="outline" onClick={onChange}>
                    New code or number
                </Button>
                <ConfirmButton
                    label="Stop calls"
                    title="Stop calling your nano?"
                    action="Stop calls"
                    size="sm"
                    onConfirm={() =>
                        router.delete(URL, { ...inBackground, ...ifOffline(setError) })
                    }
                >
                    Your code stops working. If you’re on the phone with it, that ends.
                </ConfirmButton>
            </div>
        </div>
    );
}

interface LinkProps {
    phone: Phone | null;
    onLinked: (code: string) => void;
}

function LinkPhone({ phone, onLinked }: LinkProps) {
    const { crew } = usePage<SharedProps>().props;
    const { data, setData, post, processing, errors } = useHttp<
        { nano_id: number | null; number: string },
        { code: string }
    >({ nano_id: phone?.nano_id ?? crew[0]?.id ?? null, number: phone?.number ?? '' });
    const [error, setError] = useState<string>();

    if (crew.length === 0) {
        return <p className="text-body">Hire a nano first, so there’s someone to answer.</p>;
    }

    function link() {
        setError(undefined);
        post(URL, { onSuccess: ({ code }) => onLinked(code) }).catch(() =>
            setError('That didn’t work. Check the number and your connection, and try again.'),
        );
    }

    return (
        <div className="space-y-4">
            <Field
                label="Your phone’s number"
                hint="With a plus and its country. Don’t hide it when you call."
                error={errors.number}
            >
                {(control) => (
                    <Input
                        {...control}
                        type="tel"
                        value={data.number}
                        placeholder="+4915112345678"
                        autoComplete="tel"
                        maxLength={40}
                        onChange={(event) => setData('number', event.target.value)}
                    />
                )}
            </Field>
            <NanoSelect
                crew={crew}
                nanoId={data.nano_id}
                error={errors.nano_id}
                onPick={(nano_id) => setData('nano_id', nano_id)}
            />
            <Button
                disabled={processing || data.nano_id === null || data.number.trim() === ''}
                onClick={link}
            >
                Get a code
            </Button>
            {error && !errors.number && !errors.nano_id && (
                <p role="alert" className="text-body-sm text-destructive">
                    {error}
                </p>
            )}
        </div>
    );
}
