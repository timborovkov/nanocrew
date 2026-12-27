import { Head, router, usePage } from '@inertiajs/react';
import { PlusIcon } from 'lucide-react';
import { useState } from 'react';

import Intro from '@/components/settings/Intro';
import Setting from '@/components/settings/Setting';
import ChatGptSignIn from '@/components/models/ChatGptSignIn';
import ConnectionForm from '@/components/models/ConnectionForm';
import ConnectionRow from '@/components/models/ConnectionRow';
import EffortField from '@/components/models/EffortField';
import ModelPicker from '@/components/models/ModelPicker';
import PictureModel from '@/components/models/PictureModel';
import { Button } from '@/components/ui/button';
import {
    DropdownMenu,
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import Limits from '@/components/usage/Limits';
import type { LimitsProps } from '@/components/usage/Limits';
import { MODELS_CHOICE } from '@/lib/models';
import { PROVIDER_IDS, PROVIDERS } from '@/lib/providers';
import { inBackground, inTurn } from '@/lib/saves';
import { orToast } from '@/lib/toasts';
import type { Connection, Effort, MainModel, Provider, SharedProps } from '@/lib/types';

interface Props extends LimitsProps {
    connections: Connection[];
    backupModel: { connection_id: number; name: string } | null;
    /** Without a connection, that one is gone. */
    pictureModel: { connection_id: number | null; name: string } | null;
    /** Why the last ChatGPT sign-in didn't work. */
    chatGptRefusal: string | null;
}

export default function Models({
    connections,
    backupModel,
    pictureModel,
    chatGptRefusal,
    plans,
    keys,
    allowances,
}: Props) {
    const { mainModel } = usePage<SharedProps>().props;
    const [adding, setAdding] = useState<Provider | null>(null);
    const server = mainModel?.server;

    return (
        <>
            <Head title="Models" />
            <Intro>What your nanos think with, and where it comes from.</Intro>
            <Setting
                id="main-model"
                title="Main model"
                about="Your nanos think with this, unless you give one its own model."
            >
                {mainModel?.server_is_closed && !mainModel.connection_id && (
                    <p className="mb-4 rounded-xl border bg-card p-3 text-body">
                        You need a model of your own, so connect a provider below. The server has
                        one too, but only whoever set the server up may use it. They can share it by
                        setting <code className="font-mono text-label">SHARE_SERVER_MODEL</code> to
                        true.
                    </p>
                )}
                <ModelPicker
                    label="Model"
                    url="/settings/main-model"
                    connectionId={mainModel?.connection_id ?? null}
                    model={mainModel?.connection_id ? mainModel.name : null}
                    fallback={server ? `This server’s default (${server})` : 'None'}
                />
                <div className="mt-4">
                    <EffortField
                        effort={mainModel?.effort ?? null}
                        fallback={MODELS_CHOICE}
                        hint="More effort is more careful, but slower, and uses more tokens. It changes nothing for models that can’t be told."
                        onChange={saveEffort}
                    />
                </div>
            </Setting>
            {connections.length > 0 && (
                <Setting
                    id="backup-model"
                    title="Backup model"
                    about="If a model still doesn’t answer after a few tries, your nanos finish what they’re doing with this one. Its provider then reads their work too."
                >
                    <ModelPicker
                        label="Model"
                        url="/settings/backup-model"
                        connectionId={backupModel?.connection_id ?? null}
                        model={backupModel?.name ?? null}
                        fallback="None"
                    />
                </Setting>
            )}
            {(connections.length > 0 || pictureModel) && (
                <Setting
                    id="picture-model"
                    title="Pictures"
                    about="Pick a model and your nanos can make pictures and change ones you have. They can’t until you do."
                >
                    <PictureModel model={pictureModel} connections={connections} />
                </Setting>
            )}
            <Setting
                id="providers"
                title="Providers"
                about="Connect one with your own key, or your ChatGPT plan. Only your nanos use it."
            >
                {connections.length > 0 && (
                    <ul className="mb-3 space-y-3">
                        {connections.map((connection) => (
                            <ConnectionRow key={connection.id} connection={connection} />
                        ))}
                    </ul>
                )}
                {chatGptRefusal && (
                    <p role="alert" className="mb-3 text-body-sm text-destructive">
                        {chatGptRefusal}
                    </p>
                )}
                {adding === 'chat_gpt' ? (
                    <ChatGptSignIn onClose={() => setAdding(null)} />
                ) : adding ? (
                    <ConnectionForm
                        key={adding}
                        provider={adding}
                        onClose={() => setAdding(null)}
                    />
                ) : (
                    <AddProvider onAdd={setAdding} />
                )}
            </Setting>
            <Limits plans={plans} keys={keys} allowances={allowances} />
        </>
    );
}

function saveEffort(effort: Effort | null) {
    inTurn((done) =>
        router.put(
            '/settings/effort',
            { effort },
            {
                ...inBackground,
                ...orToast,
                optimistic: ({ mainModel }) =>
                    mainModel ? { mainModel: { ...(mainModel as MainModel), effort } } : undefined,
                onFinish: done,
            },
        ),
    );
}

function AddProvider({ onAdd }: { onAdd: (provider: Provider) => void }) {
    return (
        <DropdownMenu>
            <DropdownMenuTrigger render={<Button variant="outline" />}>
                <PlusIcon /> Add provider
            </DropdownMenuTrigger>
            <DropdownMenuContent className="w-60">
                {PROVIDER_IDS.map((provider) => (
                    <DropdownMenuItem key={provider} onClick={() => onAdd(provider)}>
                        {PROVIDERS[provider].name}
                    </DropdownMenuItem>
                ))}
            </DropdownMenuContent>
        </DropdownMenu>
    );
}
