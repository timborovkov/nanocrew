import { useForm } from '@inertiajs/react';
import { useId, useState } from 'react';
import type { SubmitEvent } from 'react';

import ChatCard from '@/components/chat/ChatCard';
import TakeControl from '@/components/computer/TakeControl';
import { SecretField } from '@/components/connections/SecretFields';
import Field from '@/components/Field';
import Problem from '@/components/Problem';
import SwitchField from '@/components/SwitchField';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { cardId } from '@/lib/jump';
import { siteName } from '@/lib/keychain';
import { reveal } from '@/lib/reveal';
import { ifOffline } from '@/lib/saves';
import type { Card, Nano } from '@/lib/types';
import { useAnswer } from '@/lib/use-answer';
import { useShared } from '@/lib/use-shared';

interface Props {
    nano: Pick<Nano, 'id' | 'name'> & { is_shared?: boolean };
    card: Card;
    /** Who the nano needs this for, if it isn't for itself. */
    note: string | null;
}

/** A nano that needs a login. What's typed here goes to the keychain, and never into the chat. */
export default function LoginCard({ nano, card, note }: Props) {
    const { message_id: messageId, questions: asked } = card;
    const [wanted] = asked;
    const site = wanted?.login?.site ?? '';
    const name = siteName(site);
    const formId = useId();
    const isShared = useShared(nano);
    const { answer, sending } = useAnswer(nano.id, messageId, asked);
    const { data, setData, transform, post, processing, errors } = useForm({
        username: '',
        password: '',
        asks: true,
    });
    const [offline, setOffline] = useState<string>();
    const busy = sending || processing;

    function give(login: number | null) {
        setOffline(undefined);
        transform((form) => ({
            ...(login === null ? form : {}),
            message_id: messageId,
            calls: asked.map(({ id }) => id),
            site,
            login,
        }));
        post(`/nanos/${nano.id}/logins`, {
            preserveScroll: true,
            preserveState: true,
            ...ifOffline(setOffline),
        });
    }

    function save(event: SubmitEvent) {
        event.preventDefault();
        give(null);
    }

    return (
        <ChatCard
            id={cardId(messageId)}
            label="Needs you"
            title={`${nano.name} needs a login for ${name}`}
            actions={
                <>
                    <Button type="submit" form={formId} disabled={busy}>
                        Save and sign in
                    </Button>
                    <TakeControl
                        nano={nano}
                        label="Sign in myself"
                        variant="secondary"
                        request={`Sign in on ${name}, then press “I’m done”.`}
                        actions={
                            <Button disabled={busy} onClick={(event) => answer(event, true)}>
                                I’m done
                            </Button>
                        }
                    />
                    <Button
                        variant="ghost"
                        disabled={busy}
                        onClick={(event) => answer(event, false)}
                    >
                        Skip
                    </Button>
                </>
            }
        >
            {note && <p>{note}</p>}
            <p>
                It’s saved in your keychain for {nano.name}, and only typed on {name}. {nano.name}{' '}
                never sees the password.
                {isShared &&
                    ` Once it’s signed in, everyone in this space can have ${nano.name} do things in that account.`}
            </p>
            {site.startsWith('http://') && (
                <p className="text-warning">
                    This site isn’t encrypted, so others on the way there can read the password.
                </p>
            )}
            <OtherLogins
                logins={wanted?.other_logins ?? []}
                nanoName={nano.name}
                disabled={busy}
                onChoose={give}
            />
            <form
                id={formId}
                onSubmit={save}
                className="mt-3 max-w-sm space-y-4 text-body text-foreground"
            >
                <Field label="Username or email" error={errors.username}>
                    {(control) => (
                        <Input
                            {...control}
                            value={data.username}
                            autoComplete="off"
                            autoCapitalize="none"
                            spellCheck={false}
                            maxLength={500}
                            onChange={(event) => setData('username', event.target.value)}
                        />
                    )}
                </Field>
                <SecretField
                    label="Password"
                    value={data.password}
                    error={errors.password}
                    maxLength={1000}
                    onChange={(password) => setData('password', password)}
                />
                <SwitchField
                    label="Ask me each time"
                    hint={`This time ${nano.name} goes ahead. Later you say yes before it signs in with this.`}
                    checked={data.asks}
                    onChange={(asks) => setData('asks', asks)}
                />
                <Problem text={offline} />
            </form>
        </ChatCard>
    );
}

interface OtherLoginsProps {
    logins: { id: number; username: string }[];
    nanoName: string;
    disabled: boolean;
    onChoose: (id: number) => void;
}

/** Those its owner saved for this site before, without letting this nano use them. */
function OtherLogins({ logins, nanoName, disabled, onChoose }: OtherLoginsProps) {
    return logins.length > 0 ? (
        <div className="space-y-2 py-2">
            <p>You have a login for this site that {nanoName} may not use yet.</p>
            <div className="flex flex-wrap gap-2">
                {logins.map(({ id, username }) => (
                    <Button
                        key={id}
                        variant="secondary"
                        disabled={disabled}
                        className="max-w-full"
                        onClick={() => onChoose(id)}
                    >
                        <span className="truncate">
                            {username ? `Let it use ${reveal(username)}` : 'Let it use that one'}
                        </span>
                    </Button>
                ))}
            </div>
        </div>
    ) : null;
}
