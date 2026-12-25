import { router, useForm } from '@inertiajs/react';
import { useState } from 'react';
import type { FormEvent } from 'react';

import ConfirmButton from '@/components/ConfirmButton';
import { SecretField } from '@/components/connections/SecretFields';
import type { SlackApp } from '@/components/messaging/types';
import { Button } from '@/components/ui/button';
import { ifOffline, inBackground } from '@/lib/saves';

const URL = '/settings/messaging/slack';

/** What the app may do in Slack, so nobody has to click it together there. */
const MANIFEST = {
    display_information: { name: 'Nanocrew', description: 'Write to your nanos' },
    features: {
        app_home: {
            home_tab_enabled: false,
            messages_tab_enabled: true,
            messages_tab_read_only_enabled: false,
        },
        bot_user: { display_name: 'Nanocrew', always_online: true },
    },
    oauth_config: {
        scopes: {
            bot: ['chat:write', 'files:read', 'im:history', 'reactions:write', 'users:read'],
        },
    },
    settings: {
        event_subscriptions: { bot_events: ['message.im'] },
        socket_mode_enabled: true,
        org_deploy_enabled: false,
        token_rotation_enabled: false,
    },
};

const NEW_APP = `https://api.slack.com/apps?new_app=1&manifest_json=${encodeURIComponent(JSON.stringify(MANIFEST))}`;

/** Only for whoever installed Nanocrew. */
export default function SlackSetup({ app }: { app: SlackApp | null }) {
    const [offline, setOffline] = useState<string>();
    const { data, setData, put, processing, errors, reset } = useForm({
        app_token: '',
        bot_token: '',
    });

    function save(event: FormEvent) {
        event.preventDefault();
        setOffline(undefined);
        put(URL, { preserveScroll: true, ...ifOffline(setOffline), onSuccess: () => reset() });
    }

    return (
        <section aria-labelledby="slack-app">
            <h2 id="slack-app" className="mb-1 text-heading3 font-medium">
                Slack app
            </h2>
            <p className="mb-4 text-body text-muted-foreground">
                Everyone on this install shares one, in your own workspace. It works without a
                public address. Only you see this part.
            </p>
            {app && (
                <p className="mb-4 text-body wrap-anywhere">
                    Set up in <span className="font-medium">{app.workspace}</span>.
                </p>
            )}
            {app?.problem && (
                <p role="status" className="mb-4 text-body-sm text-warning">
                    {app.problem}
                </p>
            )}
            {!app && (
                <ol className="mb-4 list-decimal space-y-2 pl-5 text-body">
                    <li>
                        <a
                            href={NEW_APP}
                            target="_blank"
                            rel="noreferrer"
                            className="font-medium text-link hover:underline"
                        >
                            Create the app in Slack
                        </a>
                        . Everything it needs is filled in.
                    </li>
                    <li>
                        Under Basic Information, App-Level Tokens, generate one with{' '}
                        <code className="font-mono text-body-sm">connections:write</code>.
                    </li>
                    <li>
                        Under Install App, install it to your workspace and copy the bot’s token.
                    </li>
                </ol>
            )}
            <form autoComplete="off" onSubmit={save} className="space-y-4">
                <SecretField
                    label={app ? 'New app-level token' : 'App-level token'}
                    hint="It starts with xapp-."
                    value={data.app_token}
                    error={errors.app_token}
                    onChange={(token) => setData('app_token', token)}
                />
                <SecretField
                    label={app ? 'New bot token' : 'Bot token'}
                    hint="It starts with xoxb-. You can’t see either of them again."
                    value={data.bot_token}
                    error={errors.bot_token ?? offline}
                    onChange={(token) => setData('bot_token', token)}
                />
                <div className="flex flex-wrap gap-2">
                    <Button
                        type="submit"
                        variant={app ? 'outline' : 'default'}
                        disabled={processing}
                    >
                        Save
                    </Button>
                    {app && (
                        <ConfirmButton
                            label="Remove Slack"
                            title="Remove Slack?"
                            action="Remove Slack"
                            disabled={processing}
                            onConfirm={() =>
                                router.delete(URL, {
                                    ...inBackground,
                                    ...ifOffline(setOffline),
                                    onStart: () => setOffline(undefined),
                                })
                            }
                        >
                            Nobody on this install can write to their nanos from Slack any more. The
                            app itself stays in your workspace until you delete it there.
                        </ConfirmButton>
                    )}
                </div>
            </form>
        </section>
    );
}
