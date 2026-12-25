import { router, useForm } from '@inertiajs/react';
import { useState } from 'react';
import type { FormEvent } from 'react';

import ConfirmButton from '@/components/ConfirmButton';
import { SecretField } from '@/components/connections/SecretFields';
import type { Bot } from '@/components/messaging/types';
import SwitchField from '@/components/SwitchField';
import { Button } from '@/components/ui/button';
import { ifOffline, inBackground } from '@/lib/saves';

const URL = '/settings/messaging/bot';

interface Props {
    bot: Bot | null;
    webhookPossible: boolean;
}

/** Only for whoever installed Nanocrew. */
export default function TelegramBot({ bot, webhookPossible }: Props) {
    const [offline, setOffline] = useState<string>();
    const { data, setData, transform, put, processing, errors, reset } = useForm({
        token: '',
        webhook: bot?.webhook ?? false,
    });

    function save(event: FormEvent) {
        event.preventDefault();
        setOffline(undefined);
        // An empty one keeps the token that's saved...
        transform(({ token, webhook }) => ({ token: token || null, webhook }));
        put(URL, {
            preserveScroll: true,
            ...ifOffline(setOffline),
            onSuccess: () => reset('token'),
        });
    }

    return (
        <section aria-labelledby="bot">
            <h2 id="bot" className="mb-1 text-heading3 font-medium">
                Telegram bot
            </h2>
            <p className="mb-4 text-body text-muted-foreground">
                Everyone on this install shares one. In Telegram, write to @BotFather, send /newbot,
                and paste the token it gives you. Only you see this part.
            </p>
            {bot && (
                <p className="mb-4 text-body wrap-anywhere">
                    Set up as <span className="font-medium">@{bot.username}</span>.
                </p>
            )}
            {bot?.problem && (
                <p role="status" className="mb-4 text-body-sm text-warning">
                    {bot.problem}
                </p>
            )}
            <form autoComplete="off" onSubmit={save} className="space-y-4">
                <SecretField
                    label={bot ? 'New bot token' : 'Bot token'}
                    hint={
                        bot
                            ? 'Leave it empty to keep the one that’s saved.'
                            : 'You can’t see it again.'
                    }
                    value={data.token}
                    error={errors.token ?? offline}
                    required={!bot}
                    onChange={(token) => setData('token', token)}
                />
                <SwitchField
                    label="Let Telegram call this server"
                    hint={
                        webhookPossible
                            ? 'Off, the server asks Telegram for messages, which works everywhere. On, it has to be reachable from the internet.'
                            : 'The server asks Telegram for messages, which works everywhere. To turn this on, set APP_URL to a public https address.'
                    }
                    error={errors.webhook}
                    checked={data.webhook}
                    disabled={!webhookPossible && !data.webhook}
                    onChange={(webhook) => setData('webhook', webhook)}
                />
                <div className="flex flex-wrap gap-2">
                    <Button
                        type="submit"
                        variant={bot ? 'outline' : 'default'}
                        disabled={processing}
                    >
                        Save
                    </Button>
                    {bot && (
                        <ConfirmButton
                            label="Remove bot"
                            title={`Remove @${bot.username}?`}
                            action="Remove bot"
                            disabled={processing}
                            onConfirm={() =>
                                router.delete(URL, {
                                    ...inBackground,
                                    ...ifOffline(setOffline),
                                    onStart: () => setOffline(undefined),
                                })
                            }
                        >
                            Nobody on this install can write to their nanos from Telegram any more.
                        </ConfirmButton>
                    )}
                </div>
            </form>
        </section>
    );
}
